// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

//! What Shelf knows about books: the catalogue with the facts of the crawl and the
//! corrections of readers. The site and Shelf for desktop share it.

pub mod about;
pub mod edits;
pub mod recommend;
pub mod views;

use books::{Books, Mapping};
use serde::{Deserialize, Serialize};
use std::io;
use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const SUSPECTS: &str = "suspects.jsonl";

pub use books;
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
    pub year: Option<i32>,
    pub language: String,
    pub removed: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Change {
    pub kind: &'static str,
    pub id: u32,
    pub changed: u64,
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

    fn works_with(&self, _field: &str) -> Vec<u32> {
        Vec::new()
    }

    fn changes(&self) -> Vec<Change> {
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

pub fn open_crawl(directory: &Path) -> io::Result<Crawl> {
    let parts = (0..).map(|number| directory.join(format!("facts.bin.{number:03}")));
    let parts: Vec<PathBuf> = parts.take_while(|path| path.exists()).collect();
    let reader = facts::Reader::open(Mapping::new(&parts)?)?;
    let suspects = std::fs::read_to_string(directory.join(SUSPECTS)).unwrap_or_default();
    let suspects =
        suspects.lines().map(serde_json::from_str).collect::<Result<_, _>>()?;
    Ok(Crawl { reader, suspects })
}
