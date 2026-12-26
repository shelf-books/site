// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use crate::data::{self, Kind, Snapshot};
use crate::edits::{
    self, AUTHOR, EDITION, Edit, Edits, NEW, ROLES, SERIES, Target, WORK, fields,
    is_single, is_written, normalized,
};
use crate::views::{Options, formats};
use books::isbn::isbn_key;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;

pub struct Catalogue {
    edits: Arc<Edits>,
}

pub fn keep_edits_current(edits: Arc<Edits>) {
    let watched = edits.clone();
    tokio::spawn(async move {
        loop {
            data::set_edits(watched.overlay());
            watched.changed.notified().await;
        }
    });
    tokio::spawn(async move {
        loop {
            data::SWAPPED.notified().await;
            let catalogue = Arc::new(Catalogue::new(edits.clone()));
            if let Err(error) = edits.set_catalogue(catalogue).await {
                eprintln!("cannot compact the edits: {error}");
            }
            crate::purge::pages_of(&loaded().books.release).await;
        }
    });
}

impl Catalogue {
    pub fn new(edits: Arc<Edits>) -> Catalogue {
        Catalogue { edits }
    }
}

fn loaded() -> Arc<Snapshot> {
    data::current().expect("the catalogue is loaded before edits are checked")
}

fn new_values(edits: &Edits, id: u32, field: &str) -> Vec<String> {
    let overlay = edits.overlay();
    let found = overlay.about(NEW, id).filter(|edit| edit.field == field);
    found.map(|edit| edit.value.clone()).collect()
}

#[derive(Default)]
struct Printing {
    isbn: String,
    fields: BTreeMap<&'static str, String>,
}

fn printings(data: &Snapshot, id: u32, numbers: &[u32]) -> Vec<Printing> {
    let mut printings: Vec<Printing> = Vec::new();
    for &number in numbers {
        for known in data.books.details(number).printings() {
            if printings.iter().any(|printing| printing.isbn == known.isbn) {
                continue;
            }
            let year = (known.year > 0).then(|| known.year.to_string());
            let format = formats(known.formats).map(capitalized).collect::<Vec<_>>();
            let fields = [
                ("year", year.unwrap_or_default()),
                ("publisher", known.publisher.to_string()),
                ("format", format.join(", ")),
                ("language", known.language.to_string()),
            ];
            let fields = fields.into_iter().filter(|(_, value)| !value.is_empty());
            printings
                .push(Printing { isbn: known.isbn.into(), fields: fields.collect() });
        }
    }
    printings.retain(|printing| {
        let mut edits = data.edits(Kind::Edition, id);
        printing.isbn.is_empty()
            || !edits.any(|edit| {
                edit.removed && edit.field == "isbn" && edit.detail == printing.isbn
            })
    });
    for edit in
        data.edits(Kind::Edition, id).filter(|edit| !edit.removed && edit.field != "isbn")
    {
        let place = printings.iter().position(|known| known.isbn == edit.detail);
        let place = place.unwrap_or_else(|| {
            printings.push(Printing { isbn: edit.detail.clone(), ..Printing::default() });
            printings.len() - 1
        });
        let field = [
            "year",
            "publisher",
            "format",
            "pages",
            "language",
            "translator",
            "narrator",
        ];
        if let Some(field) = field.into_iter().find(|field| *field == edit.field) {
            printings[place].fields.insert(field, edit.value.clone());
        }
    }
    printings
}

fn capitalized(name: &str) -> String {
    let mut letters = name.chars();
    letters
        .next()
        .map(|first| first.to_uppercase().chain(letters).collect())
        .unwrap_or_default()
}

fn shown(data: &Snapshot, id: u32, language: &str) -> Option<u32> {
    let group = data.books.group(id)?;
    Some(data.books.shown(group, data.books.language(language)))
}

pub fn target(data: &Snapshot, edits: &Edits, kind: &str, id: u32) -> Option<Target> {
    let books = &data.books;
    let code = |language: u8| books.code(language).to_string();
    let target = |kind, id, names, authors, languages| {
        Some(Target { kind, id, names, authors, languages })
    };
    match kind {
        EDITION => self::target(data, edits, WORK, id),
        SERIES => {
            let group = books.group(id)?;
            let members =
                books.members(group).iter().map(|&member| books.edition(member));
            let members = members.filter(|edition| edition.series().is_some());
            let languages: Vec<String> =
                members.map(|edition| code(edition.language)).collect();
            if languages.is_empty() {
                return None;
            }
            target(SERIES, books.id(group), Vec::new(), Vec::new(), languages)
        }
        NEW => {
            let names = new_values(edits, id, "title");
            let languages = new_values(edits, id, "language");
            let is_known = edits.overlay().about(NEW, id).next().is_some();
            is_known.then_some(())?;
            target(NEW, id, names, new_values(edits, id, "author"), languages)
        }
        AUTHOR => {
            let index = books.author_of_number(id)?;
            let languages: Vec<u8> = books.author_languages(index).collect();
            let names = languages
                .iter()
                .map(|&language| books.author_name(index, Some(language)));
            let names =
                names.map(str::to_string).chain(books.person(index).names).collect();
            let languages = languages.into_iter().map(code).collect();
            target(AUTHOR, data.author_number(index), names, Vec::new(), languages)
        }
        WORK => {
            let group = books.group(id)?;
            let (mut names, mut authors, mut languages) =
                (Vec::new(), Vec::new(), Vec::new());
            for &member in books.members(group) {
                let (edition, card) = data.card(member);
                let credited = data.authors(edition, &card).into_iter();
                authors.extend(credited.map(|(_, name)| name.to_string()));
                names.push(card.title.to_string());
                languages.push(code(edition.language));
            }
            target(WORK, books.id(group), names, authors, languages)
        }
        _ => None,
    }
}

pub fn name(data: &Snapshot, edits: &Edits, target: &Target, language: &str) -> String {
    let books = &data.books;
    match target.kind {
        SERIES => {
            let Some(number) = shown(data, target.id, language) else {
                return String::new();
            };
            let series = data.series_of(books.edition(number));
            series.map(|series| series.name.to_string()).unwrap_or_default()
        }
        AUTHOR => books
            .author_of_number(target.id)
            .map(|index| data.author_name(index, books.language(language)).to_string())
            .unwrap_or_default(),
        NEW => {
            new_values(edits, target.id, "title").into_iter().next().unwrap_or_default()
        }
        _ => shown(data, target.id, language)
            .map(|number| data.card(number).1.title.to_string())
            .unwrap_or_default(),
    }
}

fn values(
    data: &Snapshot,
    edits: &Edits,
    target: &Target,
    language: &str,
    isbn: &str,
) -> Vec<Edit> {
    if target.kind == NEW {
        return edits.overlay().about(NEW, target.id).cloned().collect();
    }
    let value = |field: &str, value: &str| Edit {
        kind: target.kind.into(),
        id: target.id,
        field: field.into(),
        value: value.into(),
        language: if is_written(target.kind, field) {
            language.into()
        } else {
            String::new()
        },
        ..Edit::default()
    };
    let name = name(data, edits, target, language);
    let books = &data.books;
    if target.kind == SERIES {
        let first = shown(data, target.id, language).map(|number| books.edition(number));
        let first = first
            .and_then(|edition| edition.series())
            .map(|series| books.id(books.volumes(series)[0][1]));
        let summary =
            first.and_then(|id| data.edited(Kind::Series, id, "summary", language));
        let known = [value("name", &name), value("summary", summary.unwrap_or_default())];
        return known.into_iter().filter(|edit| !edit.value.is_empty()).collect();
    }
    if !isbn.is_empty() {
        let group = books.group(target.id);
        let members = group.map(|group| books.members(group)).unwrap_or_default();
        let printings = printings(data, target.id, members);
        let printing = printings.iter().find(|printing| printing.isbn == isbn);
        let known = printing.into_iter().flat_map(|printing| &printing.fields);
        let known = known.map(|(field, text)| value(field, text));
        return known
            .chain(printing.map(|printing| value("isbn", &printing.isbn)))
            .collect();
    }
    let (about, mut found) = match target.kind {
        AUTHOR => {
            let Some(index) = books.author_of_number(target.id) else {
                return Vec::new();
            };
            let person = books.person(index);
            let bio = data.bio(target.id, &person, language).0;
            let author = books.author(index);
            let years = [("born", author.born), ("died", author.died)];
            let years = years.into_iter().filter(|(_, year)| *year > 0);
            let years = years.map(|(field, year)| value(field, &format!("{year:04}")));
            let photo =
                data.edited(Kind::Author, target.id, "photo", "").unwrap_or_default();
            let texts =
                vec![value("name", &name), value("bio", &bio), value("photo", photo)];
            (data.author_about(target.id), texts.into_iter().chain(years).collect())
        }
        _ => {
            let Some(number) = shown(data, target.id, language) else {
                return Vec::new();
            };
            (
                data.work_about(target.id),
                work_values(data, target, number, language, &name, &value),
            )
        }
    };
    found.retain(|edit| !edit.value.is_empty());
    found.extend(
        about
            .sources()
            .map(|(site, url)| Edit { detail: site.into(), ..value("link", url) }),
    );
    let own = [SERIES, AUTHOR];
    let has_facts =
        |field: &&str| !is_written(target.kind, field) && !own.contains(field);
    for field in fields(target.kind).filter(has_facts) {
        let facts = about.all(field).map(|fact| Edit {
            detail: fact.detail.clone(),
            source: fact.source.clone(),
            year: fact.year.filter(|_| ["award", "adaptation"].contains(&field)),
            ..value(field, &fact.value)
        });
        let facts: Vec<Edit> = facts.collect();
        let single = is_single(target.kind, field);
        if single && !facts.is_empty() {
            found.retain(|edit| edit.field != field);
        }
        for fact in facts.into_iter().take(if single { 1 } else { usize::MAX }) {
            let is_same = |known: &Edit| {
                known.field == fact.field
                    && normalized(&known.value) == normalized(&fact.value)
                    && known.year == fact.year
            };
            if !found.iter().any(is_same) {
                found.push(fact);
            }
        }
    }
    found
}

fn work_values(
    data: &Snapshot,
    target: &Target,
    number: u32,
    language: &str,
    name: &str,
    value: &dyn Fn(&str, &str) -> Edit,
) -> Vec<Edit> {
    let edition = data.books.edition(number);
    let details = data.details(number);
    let summary = data.description(edition, &details).0;
    let cover = data.edited(Kind::Work, target.id, "cover", language).unwrap_or_default();
    let mut found =
        vec![value("title", name), value("summary", summary), value("cover", cover)];
    let year =
        data.edited(Kind::Work, target.id, "first_published", "").map(str::to_string);
    let year =
        year.or_else(|| (edition.year > 0).then(|| format!("{:04}", edition.year)));
    found.extend(year.map(|year| value("first_published", &year)));
    if let Some(series) = data.series_of(edition) {
        let detail = match series.position {
            0 => String::new(),
            position => position.to_string(),
        };
        found.push(Edit {
            detail,
            language: language.into(),
            ..value(SERIES, series.name)
        });
    }
    let card = data.card(number).1;
    for (index, name) in data.authors(edition, &card) {
        let detail = data.author_number(index).to_string();
        found.push(Edit { detail, ..value(AUTHOR, name) });
    }
    let is_left =
        |field: &str, name: &str| !data.removes(Kind::Work, target.id, field, "", name);
    for name in details.translators.iter().filter(|name| is_left("translator", name)) {
        found.push(value("translator", name));
    }
    for (role, name) in &details.contributors {
        let field = match role.as_str() {
            "translator" | "illustrator" => role.as_str(),
            _ if ROLES.iter().any(|(known, _)| known == role) => "contributor",
            _ => continue,
        };
        if is_left(field, name) {
            let detail = if field == "contributor" { role.as_str() } else { "" };
            found.push(Edit { detail: detail.into(), ..value(field, name) });
        }
    }
    found
}

impl edits::Catalogue for Catalogue {
    fn target(&self, kind: &str, id: u32) -> Option<Target> {
        target(&loaded(), &self.edits, kind, id)
    }

    fn name(&self, target: &Target, language: &str) -> String {
        name(&loaded(), &self.edits, target, language)
    }

    fn image(&self, target: &Target, language: &str) -> Option<String> {
        let data = loaded();
        match target.kind {
            AUTHOR => data.photo_path(target.id).map(|path| format!("{path}/192.avif")),
            NEW => {
                let cover =
                    new_values(&self.edits, target.id, "cover").into_iter().next()?;
                Some(format!("/i/{cover}/160.avif"))
            }
            _ => {
                let number = shown(&data, target.id, language)?;
                let path = data.cover_path(data.books.edition(number))?;
                Some(format!("{path}/160.avif"))
            }
        }
    }

    fn values(&self, target: &Target, language: &str, isbn: &str) -> Vec<Edit> {
        values(&loaded(), &self.edits, target, language, isbn)
    }

    fn editions(&self, target: &Target, language: &str) -> Vec<Value> {
        let data = loaded();
        if target.kind != WORK {
            return Vec::new();
        }
        let Some(number) = shown(&data, target.id, language) else { return Vec::new() };
        let printings = printings(&data, target.id, &[number]).into_iter();
        let printings = printings.filter(|printing| !printing.isbn.is_empty());
        printings
            .map(|printing| json!({ "isbn": printing.isbn, "values": printing.fields }))
            .collect()
    }

    fn series(&self, id: u32, language: &str) -> Option<Value> {
        let data = loaded();
        let edition = data.books.edition(shown(&data, id, language)?);
        let series = data.series_of(edition)?;
        let volumes = series.volumes.iter().map(|&(position, number)| {
            let (edition, card) = data.card(number);
            json!({ "id": data.id(edition), "title": card.title, "position": position })
        });
        let first = data.books.id(data.books.volumes(edition.series()?)[0][1]);
        let code = data.code(edition);
        let summary =
            data.edited(Kind::Series, first, "summary", code).unwrap_or_default();
        Some(json!({
            "id": series.id,
            "name": series.name,
            "summary": summary,
            "language": code,
            "works": volumes.collect::<Vec<Value>>(),
        }))
    }

    fn book_with_isbn(&self, isbn: &str) -> Option<u32> {
        let data = loaded();
        let number = data.books.isbn(isbn_key(isbn)?)?;
        Some(data.id(data.books.edition(number)))
    }

    fn has_book(&self, title: &str, authors: &[&str]) -> bool {
        let options = Options { limit: Some(20), ..Options::default() };
        let Ok(found) = loaded().search(title, options) else { return false };
        let same = |one: &str, other: &str| normalized(one) == normalized(other);
        found.results.iter().any(|book| {
            same(&book.title, title)
                && authors.iter().any(|author| {
                    book.authors.iter().any(|known| same(&known.name, author))
                })
        })
    }

    fn shows_unedited(&self, edit: &Edit) -> bool {
        shows_unedited(&loaded(), &self.edits, edit)
    }
}

pub fn shows_unedited(data: &Snapshot, edits: &Edits, edit: &Edit) -> bool {
    let data = &data.unedited();
    let Some(target) = target(data, edits, &edit.kind, edit.id) else {
        return false;
    };
    if target.kind == NEW {
        return false;
    }
    let known = match (edit.kind == EDITION, edit.language.is_empty()) {
        (true, _) => values(data, edits, &target, "", &edit.edition),
        (false, true) => target
            .languages
            .iter()
            .flat_map(|code| values(data, edits, &target, code, ""))
            .collect(),
        (false, false) => values(data, edits, &target, &edit.language, ""),
    };
    let mut known = known.iter().filter(|known| known.field == edit.field);
    if edit.value.is_empty() {
        return !edit.old.is_empty()
            && !known.any(|known| normalized(&known.value) == normalized(&edit.old));
    }
    known.any(|known| {
        normalized(&known.value) == normalized(&edit.value)
            && (&known.detail, known.year) == (&edit.detail, edit.year)
    })
}
