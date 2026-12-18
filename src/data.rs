use arc_swap::ArcSwapOption;
use books::{Books, Mapping};
use serde::Deserialize;
use std::fs::File;
use std::io::{self, Read};
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, SystemTime};

const CHECK_INTERVAL: Duration = Duration::from_secs(30);
const MANIFEST: &str = "manifest.json";
const READ_BYTES: usize = 1 << 20;
const SUSPECTS: &str = "suspects.jsonl";

pub use facts::Kind as FactKind;

#[derive(Deserialize)]
pub struct Suspect {
    pub kind: FactKind,
    pub id: u32,
    pub check: String,
    pub detail: String,
}

pub struct Crawl {
    reader: facts::Reader<Mapping>,
    pub suspects: Vec<Suspect>,
}

impl Deref for Crawl {
    type Target = facts::Reader<Mapping>;

    fn deref(&self) -> &Self::Target {
        &self.reader
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Work,
    Author,
    Series,
    Edition,
    New,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Edit {
    pub field: String,
    pub value: String,
    pub detail: String,
    pub language: String,
    pub removed: bool,
}

pub trait Overlay: Send + Sync {
    fn edits(&self, kind: Kind, id: u32) -> &[Edit];

    fn merged_into(&self, _kind: Kind, _id: u32) -> Option<u32> {
        None
    }

    fn new_books(&self) -> Vec<u32> {
        Vec::new()
    }

    fn book_of(&self, _isbn: &str) -> Option<u32> {
        None
    }

    fn volumes(&self) -> Vec<(u32, &Edit)> {
        Vec::new()
    }
}

pub struct NoEdits;

impl Overlay for NoEdits {
    fn edits(&self, _kind: Kind, _id: u32) -> &[Edit] {
        &[]
    }
}

pub struct Snapshot {
    pub books: Arc<Books>,
    pub crawl: Option<Arc<Crawl>>,
    pub edits: Arc<dyn Overlay>,
}

impl Snapshot {
    pub fn new(
        books: Arc<Books>,
        crawl: Option<Arc<Crawl>>,
        edits: Arc<dyn Overlay>,
    ) -> Snapshot {
        Snapshot { books, crawl, edits }
    }

    pub fn edits(&self, kind: Kind, id: u32) -> impl Iterator<Item = &Edit> {
        self.edits.edits(kind, id).iter()
    }

    pub fn edited(
        &self,
        kind: Kind,
        id: u32,
        field: &str,
        language: &str,
    ) -> Option<&str> {
        let fitting =
            self.edits(kind, id).filter(|edit| edit.field == field && !edit.removed);
        let fitting =
            fitting.filter(|edit| [language, ""].contains(&edit.language.as_str()));
        let best = fitting.max_by_key(|edit| !edit.language.is_empty());
        best.map(|edit| edit.value.as_str())
    }

    pub fn removes(
        &self,
        kind: Kind,
        id: u32,
        field: &str,
        language: &str,
        value: &str,
    ) -> bool {
        let mut removals =
            self.edits(kind, id).filter(|edit| edit.removed && edit.field == field);
        removals.any(|edit| {
            [language, ""].contains(&edit.language.as_str())
                && (edit.value.is_empty() || edit.value.eq_ignore_ascii_case(value))
        })
    }

    pub fn unedited(&self) -> Snapshot {
        Snapshot::new(self.books.clone(), self.crawl.clone(), Arc::new(NoEdits))
    }

    pub fn crawled(&self, kind: FactKind, id: u32) -> Vec<facts::Row> {
        self.crawl.as_ref().map(|crawl| crawl.target(kind, id)).unwrap_or_default()
    }
}

#[derive(Default, PartialEq)]
struct Seen {
    catalogue: Option<(PathBuf, Option<SystemTime>)>,
    crawl: Option<(PathBuf, Option<SystemTime>)>,
}

pub struct Store {
    current: ArcSwapOption<Snapshot>,
    catalogue: PathBuf,
    crawl: PathBuf,
    seen: Mutex<Seen>,
    edits: Mutex<Arc<dyn Overlay>>,
}

pub static STORE: LazyLock<Store> = LazyLock::new(|| {
    let directory = |name: &str, default: &str| {
        std::env::var_os(name).map_or_else(|| PathBuf::from(default), PathBuf::from)
    };
    Store {
        current: ArcSwapOption::empty(),
        catalogue: directory("CATALOGUE", "/srv/shelf/.catalogue"),
        crawl: directory("CRAWL", "/srv/shelf/crawl/current"),
        seen: Mutex::default(),
        edits: Mutex::new(Arc::new(NoEdits)),
    }
});

pub static SWAPPED: tokio::sync::Notify = tokio::sync::Notify::const_new();

pub fn current() -> Option<Arc<Snapshot>> {
    STORE.current.load_full()
}

pub fn set_edits(edits: Arc<dyn Overlay>) {
    *STORE.edits.lock().expect("edits") = edits.clone();
    if let Some(loaded) = current() {
        let snapshot = Snapshot::new(loaded.books.clone(), loaded.crawl.clone(), edits);
        STORE.current.store(Some(Arc::new(snapshot)));
    }
}

#[cfg(test)]
pub fn install(snapshot: Snapshot) {
    STORE.current.store(Some(Arc::new(snapshot)));
}

pub fn keep_updated() {
    reload();
    tokio::spawn(async {
        loop {
            tokio::time::sleep(CHECK_INTERVAL).await;
            if let Err(error) = tokio::task::spawn_blocking(reload).await {
                eprintln!("cannot reload the data: {error}");
            }
        }
    });
}

fn stamp(directory: &Path, file: &str) -> Option<(PathBuf, Option<SystemTime>)> {
    let real = std::fs::canonicalize(directory).ok()?;
    let modified =
        std::fs::metadata(real.join(file)).and_then(|file| file.modified()).ok();
    Some((real, modified))
}

fn reload() {
    let store = &*STORE;
    let seen = Seen {
        catalogue: stamp(&store.catalogue, books::INDEX),
        crawl: stamp(&store.crawl, MANIFEST),
    };
    let mut known = store.seen.lock().expect("seen");
    if *known == seen {
        return;
    }
    let loaded = current();
    let books = match (&seen.catalogue, &known.catalogue, &loaded) {
        (Some(new), Some(old), Some(loaded)) if new == old => Some(loaded.books.clone()),
        (Some((directory, _)), _, _) => {
            let opened =
                warm(directory, "books.bin").and_then(|()| Books::open(directory));
            logged(directory, opened).map(Arc::new)
        }
        (None, _, _) => None,
    };
    let books = books.or_else(|| loaded.as_ref().map(|loaded| loaded.books.clone()));
    let Some(books) = books else {
        return;
    };
    let crawl = match (&seen.crawl, &known.crawl, &loaded) {
        (Some(new), Some(old), Some(loaded)) if new == old => loaded.crawl.clone(),
        (Some((directory, _)), _, _) => {
            let opened =
                warm(directory, "facts.bin").and_then(|()| open_crawl(directory));
            logged(directory, opened).map(Arc::new)
        }
        (None, _, _) => None,
    };
    let edits = store.edits.lock().expect("edits").clone();
    eprintln!("serving catalogue {} and crawl {:?}", books.release, seen.crawl);
    store.current.store(Some(Arc::new(Snapshot::new(books, crawl, edits))));
    *known = seen;
    SWAPPED.notify_one();
}

/// Reads the files once, so that they are in memory before requests need them.
fn warm(directory: &Path, prefix: &str) -> io::Result<()> {
    let mut buffer = vec![0; READ_BYTES];
    for entry in directory.read_dir()? {
        let entry = entry?;
        if !entry.file_name().to_string_lossy().starts_with(prefix) {
            continue;
        }
        let mut file = File::open(entry.path())?;
        while file.read(&mut buffer)? > 0 {}
    }
    Ok(())
}

pub fn open_crawl(directory: &Path) -> io::Result<Crawl> {
    let parts = (0..).map(|number| directory.join(format!("facts.bin.{number:03}")));
    let parts: Vec<PathBuf> = parts.take_while(|path| path.exists()).collect();
    let reader = facts::Reader::open(Mapping::new(&parts)?)?;
    let suspects = std::fs::read_to_string(directory.join(SUSPECTS)).unwrap_or_default();
    let suspects =
        suspects.lines().map(serde_json::from_str).collect::<Result<_, _>>()?;
    Ok(Crawl { reader, suspects })
}

fn logged<T>(path: &Path, loaded: io::Result<T>) -> Option<T> {
    loaded.inspect_err(|error| eprintln!("cannot load {}: {error}", path.display())).ok()
}
