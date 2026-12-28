// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

//! The corrections of readers and which fields they can have.

use crate::Kind;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap};

const MAX_MERGES: usize = 8;

#[derive(Clone, Copy, PartialEq)]
pub enum Shape {
    Name,
    Title,
    Text,
    Pages,
    Year,
    Date,
    Language,
    Audience,
    Address,
    Isbn,
    Format,
    Number,
    Yes,
    Image,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Detail {
    None,
    Volume,
    Language,
    Site,
    Role,
    Author,
    OneOf(&'static [&'static str]),
}

pub struct Rule {
    pub kind: &'static str,
    pub field: &'static str,
    pub shape: Shape,
    pub detail: Detail,
    pub single: bool,
}

const RESULTS: Detail = Detail::OneOf(&["won", "shortlisted", "nominated"]);
const ADAPTATIONS: Detail =
    Detail::OneOf(&["film", "tv", "play", "opera", "musical", "comic", "game"]);

const fn rule(
    kind: &'static str,
    field: &'static str,
    shape: Shape,
    detail: Detail,
    single: bool,
) -> Rule {
    Rule { kind, field, shape, detail, single }
}

pub const RULES: [Rule; 70] = [
    rule("work", "title", Shape::Title, Detail::None, true),
    rule("work", "author", Shape::Name, Detail::Author, false),
    rule("work", "summary", Shape::Text, Detail::None, true),
    rule("work", "first_published", Shape::Year, Detail::None, true),
    rule("work", "series", Shape::Name, Detail::Volume, true),
    rule("work", "original_title", Shape::Title, Detail::None, true),
    rule("work", "original_language", Shape::Language, Detail::None, true),
    rule("work", "title_translation", Shape::Title, Detail::Language, false),
    rule("work", "translator", Shape::Name, Detail::Language, false),
    rule("work", "illustrator", Shape::Name, Detail::None, false),
    rule("work", "contributor", Shape::Name, Detail::Role, false),
    rule("work", "page_count", Shape::Pages, Detail::None, true),
    rule("work", "main_character", Shape::Name, Detail::None, false),
    rule("work", "setting_place", Shape::Name, Detail::None, false),
    rule("work", "setting_period", Shape::Name, Detail::None, false),
    rule("work", "tag", Shape::Name, Detail::None, false),
    rule("work", "theme", Shape::Name, Detail::None, false),
    rule("work", "form", Shape::Name, Detail::None, true),
    rule("work", "audience", Shape::Audience, Detail::None, true),
    rule("work", "award", Shape::Name, RESULTS, false),
    rule("work", "adaptation", Shape::Title, ADAPTATIONS, false),
    rule("work", "related_work", Shape::Title, Detail::None, false),
    rule("work", "link", Shape::Address, Detail::Site, false),
    rule("work", "cover", Shape::Image, Detail::None, true),
    rule("work", MERGED, Shape::Number, Detail::None, true),
    rule("work", "other", Shape::Text, Detail::None, false),
    rule("author", "name", Shape::Name, Detail::None, true),
    rule("author", "bio", Shape::Text, Detail::None, true),
    rule("author", "born", Shape::Date, Detail::None, true),
    rule("author", "birthplace", Shape::Name, Detail::None, true),
    rule("author", "died", Shape::Date, Detail::None, true),
    rule("author", "deathplace", Shape::Name, Detail::None, true),
    rule("author", "nationality", Shape::Name, Detail::None, false),
    rule("author", "occupation", Shape::Name, Detail::None, false),
    rule("author", "education", Shape::Name, Detail::None, false),
    rule("author", "writing_language", Shape::Language, Detail::None, false),
    rule("author", "movement", Shape::Name, Detail::None, false),
    rule("author", "influence", Shape::Name, Detail::None, false),
    rule("author", "pseudonym", Shape::Name, Detail::None, false),
    rule("author", "legal_name", Shape::Name, Detail::None, true),
    rule("author", "award", Shape::Name, RESULTS, false),
    rule("author", "missing_work", Shape::Title, Detail::None, false),
    rule("author", "link", Shape::Address, Detail::Site, false),
    rule("author", "photo", Shape::Image, Detail::None, true),
    rule("author", MERGED, Shape::Number, Detail::None, true),
    rule("author", "other", Shape::Text, Detail::None, false),
    rule(SERIES, "name", Shape::Title, Detail::None, true),
    rule(SERIES, "summary", Shape::Text, Detail::None, true),
    rule(EDITION, "isbn", Shape::Isbn, Detail::None, true),
    rule(EDITION, "year", Shape::Year, Detail::None, true),
    rule(EDITION, "publisher", Shape::Title, Detail::None, true),
    rule(EDITION, "format", Shape::Format, Detail::None, true),
    rule(EDITION, "pages", Shape::Pages, Detail::None, true),
    rule(EDITION, "language", Shape::Language, Detail::None, true),
    rule(EDITION, "translator", Shape::Name, Detail::None, true),
    rule(EDITION, "narrator", Shape::Name, Detail::None, true),
    rule("new", "title", Shape::Title, Detail::None, true),
    rule("new", "author", Shape::Name, Detail::None, false),
    rule("new", "language", Shape::Language, Detail::None, true),
    rule("new", "first_published", Shape::Year, Detail::None, true),
    rule("new", "summary", Shape::Text, Detail::None, true),
    rule("new", "cover", Shape::Image, Detail::None, true),
    rule("new", "isbn", Shape::Isbn, Detail::None, false),
    rule("new", "publisher", Shape::Name, Detail::None, false),
    rule("new", "page_count", Shape::Pages, Detail::None, true),
    rule("new", "series", Shape::Name, Detail::Volume, true),
    rule("new", "translator", Shape::Name, Detail::Language, false),
    rule("new", "original_title", Shape::Title, Detail::None, true),
    rule("new", "tag", Shape::Name, Detail::None, false),
    rule("new", DELETED, Shape::Yes, Detail::None, true),
];
const WRITTEN: [&str; 5] = ["title", "summary", "cover", "name", "bio"];
pub const WORK: &str = "work";
pub const AUTHOR: &str = "author";
pub const NEW: &str = "new";
pub const SERIES: &str = "series";
pub const EDITION: &str = "edition";
pub const DELETED: &str = "deleted";
pub const MERGED: &str = "merged_into";
pub const NO_IMAGE: &str = "none";
pub const ROLES: [(&str, &str); 6] = [
    ("editor", "Edited by"),
    ("narrator", "Narrated by"),
    ("foreword", "Foreword by"),
    ("afterword", "Afterword by"),
    ("cover artist", "Cover by"),
    ("photographer", "Photographs by"),
];
pub const OTHER: &str = "other";

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields, default)]
pub struct Edit {
    pub kind: String,
    pub id: u32,
    pub field: String,
    pub value: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub old: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub year: Option<i32>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub language: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub source: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub edition: String,
}

impl Edit {
    pub fn rule(&self) -> Option<&'static Rule> {
        RULES.iter().find(|rule| rule.kind == self.kind && rule.field == self.field)
    }
}

pub fn fields(kind: &str) -> impl Iterator<Item = &'static str> {
    RULES.iter().filter(move |rule| rule.kind == kind).map(|rule| rule.field)
}

pub fn is_written(kind: &str, field: &str) -> bool {
    [WORK, AUTHOR, SERIES].contains(&kind) && WRITTEN.contains(&field)
}

pub fn is_single(kind: &str, field: &str) -> bool {
    let mut rules = RULES.iter();
    rules.any(|rule| rule.kind == kind && rule.field == field && rule.single)
}

pub fn is_mark(character: char) -> bool {
    matches!(character, '\u{300}'..='\u{36f}' | '\u{900}'..='\u{dff}')
}

pub fn normalized(text: &str) -> String {
    let mut words = String::with_capacity(text.len());
    for character in text.chars().filter(|character| !"'’ʼ`".contains(*character)) {
        if character.is_alphanumeric() || is_mark(character) {
            words.extend(character.to_lowercase());
        } else if !words.ends_with(' ') {
            words.push(' ');
        }
    }
    words.trim().to_string()
}

pub fn date(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524
        - day_of_era / 146_096)
        / 365;
    let day_of_year =
        day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 { shifted_month + 3 } else { shifted_month - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

type Target = (String, u32);
type Place = (Target, String, String, String);

#[derive(Default)]
pub struct Overlay {
    added: BTreeMap<Target, Vec<Edit>>,
    removed: HashMap<(Place, String), Edit>,
    shown: HashMap<(Kind, u32), Vec<crate::Edit>>,
    pub changes: Vec<crate::Change>,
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

fn shown(edit: &Edit, removed: bool) -> crate::Edit {
    let detail = if edit.kind == EDITION { &edit.edition } else { &edit.detail };
    crate::Edit {
        field: edit.field.clone(),
        value: if removed { edit.old.clone() } else { edit.value.clone() },
        detail: detail.clone(),
        year: edit.year,
        language: edit.language.clone(),
        removed,
    }
}

impl Overlay {
    /// Of a published `edits.jsonl`. Leaves out lines that only newer versions know.
    pub fn read(lines: &str) -> Overlay {
        let edits = lines.lines().filter_map(|line| {
            let mut edit: Map<String, Value> = serde_json::from_str(line).ok()?;
            edit.remove("batch");
            edit.remove("added");
            serde_json::from_value(edit.into()).ok()
        });
        Overlay::of(edits)
    }

    pub fn of(edits: impl Iterator<Item = Edit>) -> Overlay {
        let mut overlay = Overlay::default();
        for edit in edits.filter(|edit| edit.field != OTHER) {
            overlay.add(edit);
        }
        let added = overlay.added.values().flatten().map(|edit| (edit, false));
        let removed = overlay.removed.values().map(|edit| (edit, true));
        for (edit, is_removal) in added.chain(removed) {
            let Some(kind) = kind(&edit.kind) else {
                continue;
            };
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
            let Some(further) = next(found) else {
                return Some(found);
            };
            found = further;
        }
        None
    }
}

impl crate::Overlay for Overlay {
    fn edits(&self, kind: Kind, id: u32) -> &[crate::Edit] {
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

    fn volumes(&self) -> Vec<(u32, &crate::Edit)> {
        let works = self.shown.iter().filter(|((kind, _), _)| *kind == Kind::Work);
        let edits =
            works.flat_map(|((_, id), edits)| edits.iter().map(move |edit| (*id, edit)));
        edits.filter(|(_, edit)| edit.field == SERIES && !edit.removed).collect()
    }

    fn works_with(&self, field: &str) -> Vec<u32> {
        let is_wanted = |edit: &crate::Edit| edit.field == field && !edit.removed;
        let works = self.shown.iter().filter(|((kind, _), _)| *kind == Kind::Work);
        let works = works.filter(|(_, edits)| edits.iter().any(is_wanted));
        works.map(|((_, id), _)| *id).collect()
    }

    fn changes(&self) -> Vec<crate::Change> {
        self.changes.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Overlay as _;

    #[test]
    fn later_lines_of_a_published_file_win_and_unknown_ones_are_left_out() {
        let lines = concat!(
            r#"{"batch":"a","added":1,"kind":"work","id":7,"field":"title","#,
            r#""value":"Harbor","language":"en"}"#,
            "\n",
            r#"{"batch":"b","added":2,"kind":"work","id":7,"field":"title","#,
            r#""value":"Harbour","language":"en"}"#,
            "\n{\"kind\":\"work\",\"id\":7,\"from_the_future\":true}\nbroken\n",
        );
        let overlay = Overlay::read(lines);
        let edits = overlay.edits(Kind::Work, 7);
        let values: Vec<_> = edits.iter().map(|edit| edit.value.as_str()).collect();
        assert_eq!(values, ["Harbour"]);
    }
}
