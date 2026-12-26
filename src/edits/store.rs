// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use super::{
    guard::{hex, random_bytes},
    page::normalized,
    rules::is_single,
    rules::{AUTHOR, Check, DELETED, EDITION, Edit, MERGED, NEW, OTHER, SERIES, WORK},
};
use crate::{
    data::{self, Kind},
    views::ADDED,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    fs::{self, File, OpenOptions},
    io::{self, BufRead, BufReader, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

pub const LOG: &str = "edits.log.jsonl";
const FIRST_NEW: u32 = 1000;
const MAX_MERGES: usize = 8;

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Record {
    Publish {
        added: u64,
        batch: String,
        editor: String,
        edits: Vec<Edit>,
    },
    Suggest {
        added: u64,
        batch: String,
        editor: String,
        note: String,
        edits: Vec<Edit>,
        checks: Vec<Check>,
    },
    Decide {
        added: u64,
        batch: String,
        places: Option<Vec<usize>>,
    },
    Undo {
        added: u64,
        name: String,
        places: Option<Vec<usize>>,
    },
    Compact {
        added: u64,
        batch: String,
        places: Vec<usize>,
    },
}

#[derive(Clone, Serialize)]
pub struct Entry {
    pub batch: String,
    pub editor: String,
    pub added: u64,
    #[serde(flatten)]
    pub edit: Edit,
    pub index: usize,
    #[serde(skip)]
    pub active: bool,
}

#[derive(Serialize)]
pub struct Suggestion {
    pub batch: String,
    pub editor: String,
    added: u64,
    note: String,
    pub edits: Vec<Edit>,
    checks: Vec<Check>,
    pub places: Vec<usize>,
}

pub struct Store {
    file: PathBuf,
    pub entries: Vec<Entry>,
    pub waiting: Vec<Suggestion>,
    counts: HashMap<String, usize>,
    changes: BTreeMap<(&'static str, u32), u64>,
    next_new: u32,
    read: u64,
}

pub fn random_hex(bytes: usize) -> String {
    hex(&random_bytes()[..bytes])
}

impl Store {
    pub fn open(directory: &Path) -> io::Result<Store> {
        fs::create_dir_all(directory)?;
        let file = directory.join(LOG);
        let mut store = Store {
            file: file.clone(),
            entries: Vec::new(),
            waiting: Vec::new(),
            counts: HashMap::new(),
            changes: BTreeMap::new(),
            next_new: FIRST_NEW,
            read: 0,
        };
        store.catch_up()?;
        Ok(store)
    }

    pub fn position(&self) -> u64 {
        self.read
    }

    pub fn catch_up(&mut self) -> io::Result<usize> {
        let Ok(mut opened) = File::open(&self.file) else { return Ok(0) };
        if opened.metadata()?.len() == self.read {
            return Ok(0);
        }
        opened.seek(SeekFrom::Start(self.read))?;
        let mut reader = BufReader::new(opened);
        let mut line = String::new();
        let mut applied = 0;
        while reader.read_line(&mut line)? > 0 && line.ends_with('\n') {
            let record = serde_json::from_str(&line).map_err(io::Error::other)?;
            applied += self.apply(record);
            self.read += line.len() as u64;
            line.clear();
        }
        Ok(applied)
    }

    pub fn append(&mut self, records: Vec<Record>) -> io::Result<usize> {
        let mut lines = String::new();
        for record in &records {
            lines += &(serde_json::to_string(record).map_err(io::Error::other)? + "\n");
        }
        let mut file = OpenOptions::new().create(true).append(true).open(&self.file)?;
        file.write_all(lines.as_bytes())?;
        file.sync_data()?;
        self.catch_up()
    }

    fn apply(&mut self, record: Record) -> usize {
        match record {
            Record::Publish { added, batch, editor, edits } => {
                for edit in edits {
                    if edit.kind == NEW {
                        self.next_new = self.next_new.max(edit.id + 1);
                    }
                    self.changes.extend(changed(&edit, added));
                    let count = self.counts.entry(batch.clone()).or_default();
                    let (batch, editor) = (batch.clone(), editor.clone());
                    let index = *count;
                    *count += 1;
                    self.entries.push(Entry {
                        batch,
                        editor,
                        added,
                        edit,
                        index,
                        active: true,
                    });
                }
                0
            }
            Record::Suggest { added, batch, editor, note, edits, checks } => {
                let places = (0..edits.len()).collect();
                let suggestion =
                    Suggestion { batch, editor, added, note, edits, checks, places };
                self.waiting.push(suggestion);
                0
            }
            Record::Decide { batch, places, .. } => {
                self.decide(&batch, places.as_deref())
            }
            Record::Undo { added, name, places } => {
                let undone = self.undo(&name, places.as_deref());
                self.changes
                    .extend(undone.iter().filter_map(|edit| changed(edit, added)));
                undone.len()
            }
            Record::Compact { batch, places, .. } => {
                self.undo(&batch, Some(&places)).len()
            }
        }
    }

    fn undo(&mut self, name: &str, places: Option<&[usize]>) -> Vec<Edit> {
        let is_chosen = |entry: &Entry| match places {
            Some(places) => entry.batch == name && places.contains(&entry.index),
            None => entry.batch == name || entry.editor == name,
        };
        let chosen =
            self.entries.iter_mut().filter(|entry| entry.active && is_chosen(entry));
        let undone = chosen.map(|entry| {
            entry.active = false;
            entry.edit.clone()
        });
        undone.collect()
    }

    fn decide(&mut self, batch: &str, places: Option<&[usize]>) -> usize {
        let Some(suggestion) = self.waiting.iter_mut().find(|known| known.batch == batch)
        else {
            return 0;
        };
        let before = suggestion.places.len();
        let is_left =
            |place: &usize| places.is_some_and(|places| !places.contains(place));
        let kept: Vec<bool> = suggestion.places.iter().map(is_left).collect();
        let mut kept_edits = kept.iter();
        suggestion.edits.retain(|_| *kept_edits.next().unwrap_or(&false));
        let mut kept_checks = kept.iter();
        suggestion.checks.retain(|_| *kept_checks.next().unwrap_or(&false));
        suggestion.places.retain(is_left);
        let decided = before - suggestion.places.len();
        self.waiting.retain(|suggestion| !suggestion.places.is_empty());
        decided
    }

    pub fn next_new(&self) -> u32 {
        self.next_new
    }

    pub fn active(&self) -> impl DoubleEndedIterator<Item = &Entry> {
        self.entries.iter().filter(|entry| entry.active)
    }

    pub fn overlay(&self) -> Overlay {
        let changes = self.changes.iter();
        let changes =
            changes.map(|(&(kind, id), &changed)| data::Change { kind, id, changed });
        Overlay {
            changes: changes.collect(),
            ..Overlay::of(self.active().map(|entry| entry.edit.clone()))
        }
    }

    pub fn export(&self) -> String {
        let lines = self.active().map(|entry| {
            let mut line = json!({ "batch": entry.batch, "added": entry.added });
            line.as_object_mut().expect("object").extend(object(&entry.edit));
            line.to_string() + "\n"
        });
        lines.collect()
    }
}

fn changed(edit: &Edit, added: u64) -> Option<((&'static str, u32), u64)> {
    let entry = match edit.kind.as_str() {
        _ if edit.field == OTHER => return None,
        WORK | EDITION => (WORK, edit.id),
        NEW => (WORK, ADDED + edit.id),
        AUTHOR => (AUTHOR, edit.id),
        SERIES => (SERIES, edit.id),
        _ => return None,
    };
    Some((entry, added))
}

fn object(edit: &Edit) -> serde_json::Map<String, Value> {
    match json!(edit) {
        Value::Object(map) => map,
        _ => serde_json::Map::new(),
    }
}

type Target = (String, u32);
type Place = (Target, String, String, String);

#[derive(Default)]
pub struct Overlay {
    added: BTreeMap<Target, Vec<Edit>>,
    removed: HashMap<(Place, String), Edit>,
    shown: HashMap<(Kind, u32), Vec<data::Edit>>,
    changes: Vec<data::Change>,
}

fn target(kind: &str, id: u32) -> Target {
    (kind.to_string(), id)
}

fn place(edit: &Edit) -> Place {
    let target = target(&edit.kind, edit.id);
    (target, edit.field.clone(), edit.language.clone(), edit.edition.clone())
}

fn kind(name: &str) -> Option<Kind> {
    match name {
        WORK => Some(Kind::Work),
        AUTHOR => Some(Kind::Author),
        SERIES => Some(Kind::Series),
        EDITION => Some(Kind::Edition),
        NEW => Some(Kind::New),
        _ => None,
    }
}

fn shown(edit: &Edit, removed: bool) -> data::Edit {
    let detail = if edit.kind == EDITION { &edit.edition } else { &edit.detail };
    data::Edit {
        field: edit.field.clone(),
        value: if removed { edit.old.clone() } else { edit.value.clone() },
        detail: detail.clone(),
        year: edit.year,
        language: edit.language.clone(),
        removed,
    }
}

impl Overlay {
    pub fn of(edits: impl Iterator<Item = Edit>) -> Overlay {
        let mut overlay = Overlay::default();
        for edit in edits.filter(|edit| edit.field != OTHER) {
            overlay.add(edit);
        }
        let added = overlay.added.values().flatten().map(|edit| (edit, false));
        let removed = overlay.removed.values().map(|edit| (edit, true));
        for (edit, is_removal) in added.chain(removed) {
            let Some(kind) = kind(&edit.kind) else { continue };
            let list = overlay.shown.entry((kind, edit.id)).or_default();
            list.push(shown(edit, is_removal));
        }
        overlay
    }

    fn add(&mut self, edit: Edit) {
        let place = place(&edit);
        if edit.field == DELETED {
            self.added.remove(&place.0);
            return;
        }
        let old = normalized(&edit.old);
        let is_single = is_single(&edit.kind, &edit.field);
        let added = self.added.entry(place.0.clone()).or_default();
        added.retain(|known| {
            let is_replaced = is_single || normalized(&known.value) == old;
            self::place(known) != place || !is_replaced
        });
        if !old.is_empty() {
            self.removed.insert((place.clone(), old), edit.clone());
        }
        if !edit.value.is_empty() {
            self.removed.remove(&(place, normalized(&edit.value)));
            added.push(edit);
        }
    }

    pub fn about(&self, kind: &str, id: u32) -> impl Iterator<Item = &Edit> {
        self.added.get(&target(kind, id)).into_iter().flatten()
    }

    pub fn all(&self, kind: &str) -> impl Iterator<Item = &Edit> {
        let kinds = target(kind, 0)..=target(kind, u32::MAX);
        self.added.range(kinds).flat_map(|(_, edits)| edits)
    }

    pub fn text(&self, kind: &str, id: u32, field: &str, language: &str) -> Option<&str> {
        let mut edits = self.about(kind, id);
        let found = edits.find(|edit| edit.field == field && edit.language == language);
        found.map(|edit| edit.value.as_str())
    }

    pub fn merged(&self, kind: &str, id: u32) -> Option<u32> {
        let next = |id| self.text(kind, id, MERGED, "")?.parse::<u32>().ok();
        let mut found = next(id)?;
        for _ in 0..MAX_MERGES {
            let Some(further) = next(found) else { return Some(found) };
            found = further;
        }
        None
    }
}

impl data::Overlay for Overlay {
    fn edits(&self, kind: Kind, id: u32) -> &[data::Edit] {
        self.shown.get(&(kind, id)).map_or(&[], Vec::as_slice)
    }

    fn merged_into(&self, kind: Kind, id: u32) -> Option<u32> {
        let name = match kind {
            Kind::Work => WORK,
            Kind::Author => AUTHOR,
            _ => return None,
        };
        self.merged(name, id)
    }

    fn new_books(&self) -> Vec<u32> {
        let kinds = target(NEW, 0)..=target(NEW, u32::MAX);
        let books = self.added.range(kinds).rev().filter(|(_, edits)| !edits.is_empty());
        books.map(|((_, id), _)| *id).collect()
    }

    fn book_of(&self, isbn: &str) -> Option<u32> {
        let mut edits = self.all(EDITION);
        edits.find(|edit| edit.edition == isbn).map(|edit| edit.id)
    }

    fn volumes(&self) -> Vec<(u32, &data::Edit)> {
        let works = self.shown.iter().filter(|((kind, _), _)| *kind == Kind::Work);
        let edits =
            works.flat_map(|((_, id), edits)| edits.iter().map(move |edit| (*id, edit)));
        edits.filter(|(_, edit)| edit.field == SERIES && !edit.removed).collect()
    }

    fn works_with(&self, field: &str) -> Vec<u32> {
        let is_wanted = |edit: &data::Edit| edit.field == field && !edit.removed;
        let works = self.shown.iter().filter(|((kind, _), _)| *kind == Kind::Work);
        let works = works.filter(|(_, edits)| edits.iter().any(is_wanted));
        works.map(|((_, id), _)| *id).collect()
    }

    fn changes(&self) -> Vec<data::Change> {
        self.changes.clone()
    }
}

pub fn migrate(old: &Path, new: &Path) -> io::Result<usize> {
    let mut records: Vec<Record> = Vec::new();
    let mut last: Option<(String, String, u64, Vec<Edit>)> = None;
    for line in old_lines(&old.join("edits.jsonl"))? {
        let added = line["added"].as_u64().unwrap_or_default();
        if let Some(name) = line["undo"].as_str() {
            records.extend(last.take().map(published));
            let places = places(&line);
            records.push(Record::Undo { added, name: name.into(), places });
            continue;
        }
        let text = |name: &str| line[name].as_str().unwrap_or_default().to_string();
        let (batch, editor) = (text("batch"), text("editor"));
        let mut edit = line.clone();
        let fields = edit.as_object_mut().expect("lines are objects");
        for name in ["batch", "editor", "added"] {
            fields.remove(name);
        }
        let edit: Edit = serde_json::from_value(edit).map_err(io::Error::other)?;
        match &mut last {
            Some((known, by, _, edits)) if *known == batch && *by == editor => {
                edits.push(edit);
            }
            _ => {
                records.extend(last.take().map(published));
                last = Some((batch, editor, added, vec![edit]));
            }
        }
    }
    records.extend(last.map(published));
    for line in old_lines(&old.join("suggestions.jsonl"))? {
        records.push(suggestion(line)?);
    }
    records.sort_by_key(added);
    fs::create_dir_all(new)?;
    if new.join(LOG).exists() {
        return Err(io::Error::other(format!("{} exists already", LOG)));
    }
    let count = records.len();
    Store::open(new)?.append(records)?;
    let images = old.join("images");
    if images.exists() {
        copy_tree(&images, &new.join("images"))?;
    }
    for name in ["edits.key", "edits.closed"] {
        if old.join(name).exists() {
            fs::copy(old.join(name), new.join(name))?;
        }
    }
    Ok(count)
}

fn published((batch, editor, added, edits): (String, String, u64, Vec<Edit>)) -> Record {
    Record::Publish { added, batch, editor, edits }
}

fn suggestion(line: Value) -> io::Result<Record> {
    let added = line["added"].as_u64().unwrap_or_default();
    if let Some(batch) = line["decided"].as_str() {
        let places = places(&line);
        return Ok(Record::Decide { added, batch: batch.into(), places });
    }
    let text = |name: &str| line[name].as_str().unwrap_or_default().to_string();
    let edits = serde_json::from_value(line["edits"].clone());
    let checks = serde_json::from_value(line["checks"].clone());
    Ok(Record::Suggest {
        added,
        batch: text("batch"),
        editor: text("editor"),
        note: text("note"),
        edits: edits.map_err(io::Error::other)?,
        checks: checks.map_err(io::Error::other)?,
    })
}

fn places(line: &Value) -> Option<Vec<usize>> {
    let places = line["places"].as_array()?;
    Some(places.iter().filter_map(|at| Some(at.as_u64()? as usize)).collect())
}

fn added(record: &Record) -> u64 {
    match record {
        Record::Publish { added, .. }
        | Record::Suggest { added, .. }
        | Record::Decide { added, .. }
        | Record::Undo { added, .. }
        | Record::Compact { added, .. } => *added,
    }
}

fn old_lines(file: &Path) -> io::Result<Vec<Value>> {
    let Ok(opened) = File::open(file) else { return Ok(Vec::new()) };
    let lines = BufReader::new(opened).lines().map_while(Result::ok);
    let lines = lines.filter(|line| !line.trim().is_empty());
    lines.map(|line| serde_json::from_str(&line).map_err(io::Error::other)).collect()
}

fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        match entry.file_type()?.is_dir() {
            true => copy_tree(&entry.path(), &target)?,
            false => fs::copy(entry.path(), target).map(|_| ())?,
        }
    }
    Ok(())
}
