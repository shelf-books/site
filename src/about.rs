use crate::data::Edit;
use crate::edits::{fields, is_single};
use facts::{Kind, Row};

const MAX_PER_FIELD: usize = 10;
const MAX_TEXT: usize = 5000;
const MAX_OCCUPATIONS: usize = 6;
const RUSSIAN_LABELS: &str = "fantlab";

const WORK_FIELDS: [(&str, &str); 15] = [
    ("first_published", "first_published"),
    ("original_title", "original_title"),
    ("original_language", "original_language"),
    ("form", "form"),
    ("audience", "audience"),
    ("pages", "page_count"),
    ("character", "main_character"),
    ("setting", "setting_place"),
    ("period", "setting_period"),
    ("award", "award"),
    ("translation", "title_translation"),
    ("translator", "translator"),
    ("illustrator", "illustrator"),
    ("genre", "tag"),
    ("website", "link"),
];

const AUTHOR_FIELDS: [(&str, &str); 13] = [
    ("born", "born"),
    ("died", "died"),
    ("birthplace", "birthplace"),
    ("deathplace", "deathplace"),
    ("nationality", "nationality"),
    ("occupation", "occupation"),
    ("education", "education"),
    ("language", "writing_language"),
    ("influence", "influence"),
    ("pseudonym", "pseudonym"),
    ("legal_name", "legal_name"),
    ("award", "award"),
    ("website", "link"),
];

const LABELLED: [&str; 10] = [
    "form",
    "audience",
    "main_character",
    "setting_place",
    "setting_period",
    "tag",
    "nationality",
    "occupation",
    "birthplace",
    "deathplace",
];

#[derive(Clone, Debug, PartialEq)]
pub struct Fact {
    pub field: &'static str,
    pub value: String,
    pub detail: String,
    pub year: Option<i32>,
    pub language: String,
    sites: u64,
}

#[derive(Default)]
pub struct About {
    facts: Vec<Fact>,
}

impl About {
    pub fn of_work(rows: &[Row]) -> About {
        About::new(rows, Kind::Book, &WORK_FIELDS)
    }

    pub fn of_author(rows: &[Row]) -> About {
        About::new(rows, Kind::Author, &AUTHOR_FIELDS)
    }

    fn new(rows: &[Row], kind: Kind, fields: &[(&str, &'static str)]) -> About {
        let mut facts: Vec<Fact> = Vec::new();
        for row in rows.iter().filter(|row| row.kind == kind) {
            let found = row.facts.iter().filter_map(|fact| {
                let (_, field) = fields.iter().find(|(name, _)| *name == fact.field)?;
                let is_russian = row.site == RUSSIAN_LABELS && LABELLED.contains(field);
                let value = fact.value.trim();
                let is_kept = !is_russian && !value.is_empty() && value.len() <= MAX_TEXT;
                is_kept.then(|| read(field, value, &fact.detail, fact.sites))
            });
            for fact in found.flatten() {
                let same = |known: &Fact| {
                    known.field == fact.field
                        && known.value.eq_ignore_ascii_case(&fact.value)
                };
                match facts.iter_mut().find(|known| same(known)) {
                    Some(known) if known.sites < fact.sites => *known = fact,
                    Some(_) => {}
                    None => facts.push(fact),
                }
            }
        }
        facts.sort_by_key(|fact| std::cmp::Reverse(fact.sites));
        let mut counted: Vec<&'static str> = Vec::new();
        facts.retain(|fact| {
            counted.push(fact.field);
            counted.iter().filter(|field| **field == fact.field).count() <= MAX_PER_FIELD
        });
        About { facts }
    }

    pub fn edited<'a>(
        mut self,
        kind: &str,
        edits: impl Iterator<Item = &'a Edit>,
    ) -> About {
        let mut added: Vec<Fact> = Vec::new();
        for edit in edits {
            if edit.removed {
                self.facts.retain(|fact| !is_removed_by(fact, edit));
                continue;
            }
            let Some(field) = fields(kind).find(|field| *field == edit.field) else {
                continue;
            };
            let Some(mut fact) = read(field, edit.value.trim(), &edit.detail, u64::MAX)
            else {
                continue;
            };
            if field == "link" && !edit.detail.is_empty() {
                fact.detail.clone_from(&edit.detail);
            }
            fact.language.clone_from(&edit.language);
            added.push(fact);
        }
        for fact in &added {
            let is_replaced = |known: &Fact| {
                known.field == fact.field
                    && (is_single(kind, fact.field)
                        || known.value.eq_ignore_ascii_case(&fact.value))
            };
            self.facts.retain(|known| !is_replaced(known));
        }
        added.append(&mut self.facts);
        About { facts: added }
    }

    pub fn all(&self, field: &str) -> impl Iterator<Item = &Fact> {
        self.facts.iter().filter(move |fact| fact.field == field)
    }

    pub fn first(&self, field: &str) -> Option<&Fact> {
        self.all(field).next()
    }

    pub fn value(&self, field: &str) -> Option<&str> {
        self.first(field).map(|fact| fact.value.as_str())
    }

    pub fn values(&self, field: &str) -> Vec<&str> {
        self.all(field).map(|fact| fact.value.as_str()).collect()
    }

    pub fn owned(&self, field: &str) -> Vec<String> {
        self.all(field).map(|fact| fact.value.clone()).collect()
    }

    pub fn links(&self) -> impl Iterator<Item = (&str, &str)> {
        self.all("link").map(|fact| (fact.detail.as_str(), fact.value.as_str()))
    }

    pub fn occupations(&self) -> Vec<String> {
        let mut found: Vec<String> = Vec::new();
        for text in self
            .values("occupation")
            .iter()
            .flat_map(|value| value.split(['/', ',', ';']))
        {
            let words = text.to_lowercase().replace(['-', '_'], " ");
            let name = words.split_whitespace().collect::<Vec<_>>().join(" ");
            if !name.is_empty() && !found.contains(&name) {
                found.push(name);
            }
        }
        found.truncate(MAX_OCCUPATIONS);
        found
    }
}

fn is_removed_by(fact: &Fact, edit: &Edit) -> bool {
    let is_value = edit.value.is_empty() || fact.value.eq_ignore_ascii_case(&edit.value);
    fact.field == edit.field && is_value
}

fn read(field: &'static str, value: &str, detail: &str, sites: u64) -> Option<Fact> {
    let mut fact = Fact {
        field,
        value: value.to_string(),
        detail: String::new(),
        year: None,
        language: String::new(),
        sites,
    };
    match field {
        "first_published" => fact.year = Some(year(value)?),
        "page_count" => {
            fact.value = value.parse::<u32>().ok().filter(|&pages| pages > 0)?.to_string()
        }
        "original_language" if value.len() != 2 => return None,
        "award" | "title_translation" => {
            let (note, when) = detail.rsplit_once(' ').unwrap_or((detail, ""));
            let (note, when) = match year(when) {
                Some(found) => (note, Some(found)),
                None => (detail, year(detail)),
            };
            fact.detail =
                note.split(' ').next().filter(|_| when.is_some()).unwrap_or(note).into();
            fact.year = when;
        }
        "link" => {
            is_address(value).then_some(())?;
            fact.detail = "Website".into();
        }
        _ => {}
    }
    Some(fact)
}

fn year(text: &str) -> Option<i32> {
    let digits: String = text.chars().take_while(char::is_ascii_digit).collect();
    let year = digits.parse().ok().filter(|year| (1..=3000).contains(year))?;
    (digits.len() == 4).then_some(year)
}

fn is_address(text: &str) -> bool {
    let rest = text.strip_prefix("https://").or_else(|| text.strip_prefix("http://"));
    let host = rest.and_then(|rest| rest.split(['/', '?', '#', ':']).next());
    let is_host = |host: &str| {
        let is_valid = |byte: u8| byte.is_ascii_alphanumeric() || b".-".contains(&byte);
        !host.is_empty() && host.bytes().all(is_valid)
    };
    let is_odd = |character: char| character.is_whitespace() || character == '"';
    host.is_some_and(is_host) && text.len() <= 400 && !text.contains(is_odd)
}

#[cfg(test)]
mod tests {
    use super::*;
    use facts::Fact as Said;

    fn row(site: &str, facts: &[(&str, &str, &str, u64)]) -> Row {
        let facts = facts.iter().map(|&(field, value, detail, sites)| Said {
            field: field.into(),
            value: value.into(),
            detail: detail.into(),
            sites,
        });
        Row {
            site: site.into(),
            kind: Kind::Book,
            id: "1".into(),
            url: String::new(),
            target: (Kind::Book, 1),
            fetched: 0,
            facts: facts.collect(),
        }
    }

    #[test]
    fn site_facts_become_fields_once_with_the_most_agreed_first() {
        let rows = [
            row(
                "wikidata",
                &[("award", "Hugo Award", "won 1966", 1), ("genre", "fantasy", "", 1)],
            ),
            row("fantlab", &[("genre", "Фэнтези", "", 3), ("pages", "0", "", 1)]),
            row(
                "hardcover",
                &[("genre", "Fantasy", "", 2), ("first_published", "1965-08-01", "", 2)],
            ),
        ];
        let about = About::of_work(&rows);
        assert_eq!(about.values("tag"), ["Fantasy"]);
        let award = about.first("award").unwrap();
        assert_eq!((award.detail.as_str(), award.year), ("won", Some(1966)));
        assert_eq!(about.first("first_published").unwrap().year, Some(1965));
        assert_eq!(about.value("page_count"), None);
    }

    #[test]
    fn facts_of_a_works_authors_and_series_stay_off_the_work() {
        let mut author = row("sfadb", &[("award", "Lantern Prize", "won 1988", 1)]);
        author.kind = Kind::Author;
        let mut series =
            row("wikidata", &[("website", "https://orchards.example/", "", 1)]);
        series.kind = Kind::Series;
        let book = row("isfdb", &[("award", "Hearth Award", "won 1990", 1)]);
        let about = About::of_work(&[author, series, book]);
        assert_eq!(about.values("award"), ["Hearth Award"]);
        assert_eq!(about.links().count(), 0);
    }

    #[test]
    fn only_web_addresses_are_links() {
        let rows = [row(
            "wikidata",
            &[("website", "javascript:x", "", 1), ("website", "https://a.org/", "", 1)],
        )];
        let about = About::of_work(&rows);
        assert_eq!(about.links().collect::<Vec<_>>(), [("Website", "https://a.org/")]);
    }
}
