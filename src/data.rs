// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use arc_swap::ArcSwapOption;
use books::Books;
pub use reader::*;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, SystemTime};

const CHECK_INTERVAL: Duration = Duration::from_secs(30);
const MANIFEST: &str = "manifest.json";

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

/// How many books and authors the catalogue has.
pub fn size() -> [usize; 2] {
    let loaded = current();
    loaded.map_or([0, 0], |data| [data.books.group_count(), data.books.author_count()])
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
            logged(directory, Books::open(directory)).map(Arc::new)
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
            logged(directory, open_crawl(directory)).map(Arc::new)
        }
        (None, _, _) => None,
    };
    let edits = store.edits.lock().expect("edits").clone();
    eprintln!("serving catalogue {} and crawl {:?}", books.release, seen.crawl);
    store.current.store(Some(Arc::new(Snapshot::new(books, crawl, edits))));
    *known = seen;
    SWAPPED.notify_one();
}

fn logged<T>(path: &Path, loaded: io::Result<T>) -> Option<T> {
    loaded.inspect_err(|error| eprintln!("cannot load {}: {error}", path.display())).ok()
}
