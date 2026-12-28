// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use crate::Edit;
use crate::edits::{AUTHOR, WORK, fields, is_single};
use facts::{Kind, Row};

const MAX_PER_FIELD: usize = 10;
const MAX_AWARDS: usize = 60;
const MAX_TEXT: usize = 5000;
const MAX_OCCUPATIONS: usize = 6;
pub const WEBSITE: &str = "Website";
const RESULTS: [&str; 5] = ["won", "shortlisted", "longlisted", "nominated", "listed"];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const RUSSIAN_LABELS: &str = "fantlab";
const UNKNOWN: [&str; 2] = ["unknown value", "no value"];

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
    pub source: String,
    sites: u64,
}

#[derive(Default)]
pub struct About {
    facts: Vec<Fact>,
    sources: Vec<(String, String)>,
}

impl About {
    pub fn of_work<'a>(rows: &[Row], edits: impl Iterator<Item = &'a Edit>) -> About {
        let rows = attached(rows, Kind::Book, edits);
        About::new(&rows, WORK, &WORK_FIELDS)
    }

    pub fn of_author<'a>(
        rows: &[Row],
        born: Option<i32>,
        edits: impl Iterator<Item = &'a Edit>,
    ) -> About {
        let rows = attached(rows, Kind::Author, edits);
        let born =
            born.or_else(|| most_common(rows.iter().filter_map(|row| born_in(row))));
        let rows: Vec<&Row> =
            rows.into_iter().filter(|row| is_born_in(row, born)).collect();
        About::new(&rows, AUTHOR, &AUTHOR_FIELDS)
    }

    fn new(rows: &[&Row], kind: &str, fields: &[(&str, &'static str)]) -> About {
        let mut facts: Vec<Fact> = Vec::new();
        for row in rows {
            let found = row.facts.iter().filter_map(|fact| {
                let (_, field) = fields.iter().find(|(name, _)| *name == fact.field)?;
                let is_russian = row.site == RUSSIAN_LABELS && LABELLED.contains(field);
                let value = fact.value.trim();
                let is_known = !value.is_empty() && !UNKNOWN.contains(&value);
                let is_kept = !is_russian && is_known && value.len() <= MAX_TEXT;
                is_kept.then(|| read(field, value, &fact.detail, fact.sites))
            });
            let found =
                found.flatten().map(|fact| Fact { source: row.url.clone(), ..fact });
            for fact in found {
                match facts.iter_mut().find(|known| is_same(known, &fact)) {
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
            let most = match fact.field {
                field if is_single(kind, field) => 1,
                "award" => MAX_AWARDS,
                _ => MAX_PER_FIELD,
            };
            counted.iter().filter(|field| **field == fact.field).count() <= most
        });
        let sources = rows.iter().filter(|row| is_address(&row.url));
        let sources = sources.map(|row| (row.site.clone(), row.url.clone())).collect();
        About { facts, sources }
    }

    pub fn edited<'a>(
        mut self,
        kind: &str,
        edits: impl Iterator<Item = &'a Edit>,
    ) -> About {
        let mut added: Vec<Fact> = Vec::new();
        for edit in edits {
            if edit.removed {
                let is_field = is_single(kind, &edit.field);
                self.facts.retain(|fact| !is_removed_by(fact, edit, is_field));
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
            fact.year = fact.year.or(edit.year);
            fact.language.clone_from(&edit.language);
            added.push(fact);
        }
        for fact in &added {
            let is_replaced = |known: &Fact| {
                known.field == fact.field
                    && (is_single(kind, fact.field) || is_same(known, fact))
            };
            self.facts.retain(|known| !is_replaced(known));
        }
        added.append(&mut self.facts);
        About { facts: added, sources: self.sources }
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

    pub fn sources(&self) -> impl Iterator<Item = (&str, &str)> {
        self.sources.iter().map(|(site, url)| (site.as_str(), url.as_str()))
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

fn attached<'a, 'b>(
    rows: &'a [Row],
    kind: Kind,
    edits: impl Iterator<Item = &'b Edit>,
) -> Vec<&'a Row> {
    let detached: Vec<&str> = edits
        .filter(|edit| edit.removed && edit.field == "link")
        .map(|edit| edit.value.trim())
        .collect();
    let is_attached =
        |row: &&Row| row.kind == kind && !detached.contains(&row.url.as_str());
    rows.iter().filter(is_attached).collect()
}

fn born_in(row: &Row) -> Option<i32> {
    row.facts.iter().find(|fact| fact.field == "born").and_then(|fact| year(&fact.value))
}

fn is_born_in(row: &Row, wanted: Option<i32>) -> bool {
    let (Some(year), Some(wanted)) = (born_in(row), wanted) else {
        return true;
    };
    year == wanted
}

fn most_common(years: impl Iterator<Item = i32>) -> Option<i32> {
    let years: Vec<i32> = years.collect();
    let count = |year: &i32| years.iter().filter(|other| *other == year).count();
    years.iter().copied().max_by_key(count)
}

/// An award counts once for each year and outcome, everything else once.
fn is_same(known: &Fact, fact: &Fact) -> bool {
    let is_award = fact.field == "award";
    known.field == fact.field
        && known.value.eq_ignore_ascii_case(&fact.value)
        && (!is_award || (known.year, &known.detail) == (fact.year, &fact.detail))
}

fn is_removed_by(fact: &Fact, edit: &Edit, is_field: bool) -> bool {
    let is_value =
        is_field || edit.value.is_empty() || fact.value.eq_ignore_ascii_case(&edit.value);
    fact.field == edit.field && is_value
}

fn read(field: &'static str, value: &str, detail: &str, sites: u64) -> Option<Fact> {
    if is_broken(value) || is_broken(detail) {
        return None;
    }
    let mut fact = Fact {
        field,
        value: value.to_string(),
        detail: String::new(),
        year: None,
        language: String::new(),
        source: String::new(),
        sites,
    };
    match field {
        "first_published" => fact.year = Some(year(value)?),
        "page_count" => {
            fact.value = value.parse::<u32>().ok().filter(|&pages| pages > 0)?.to_string()
        }
        "born" | "died" => fact.value = date(value)?,
        "original_language" if value.len() != 2 => return None,
        "award" => {
            let (result, rest) = detail.split_once(' ').unwrap_or((detail, ""));
            fact.year = year(rest);
            fact.detail = if RESULTS.contains(&result) { result } else { "" }.into();
        }
        "title_translation" if year(detail).is_some() => return None,
        "title_translation" => {
            let (language, rest) = detail.split_once(' ').unwrap_or((detail, ""));
            fact.year = year(rest);
            fact.detail = language.into();
        }
        "link" => {
            is_address(value).then_some(())?;
            fact.detail = WEBSITE.into();
        }
        _ => {}
    }
    Some(fact)
}

/// Whether a website's text lost letters that were read in the wrong encoding.
pub fn is_broken(text: &str) -> bool {
    text.contains(char::REPLACEMENT_CHARACTER)
}

/// `1478-02-07`, `1478-02`, `1478`, `7 February 1478` or `484 BCE` as `1478-02-07`,
/// `1478-02`, `1478` or `-0484`. Centuries, decades and days without a year are no date.
fn date(text: &str) -> Option<String> {
    let before_christ = text.strip_prefix('-').or_else(|| text.strip_suffix(" BCE"));
    let sign = if before_christ.is_some() { "-" } else { "" };
    let stated = before_christ.or_else(|| text.strip_suffix(" CE")).unwrap_or(text);
    let mut parts: Vec<&str> = stated.split(['-', ' ']).collect();
    if stated.contains(' ') {
        parts.reverse();
    }

    let (year, rest) = parts.split_first()?;
    let has_era = stated.len() < text.len();
    let is_year = has_era || year.len() >= 3;
    let year: u16 = year.parse().ok()?;
    if !is_year || !(1..=3000).contains(&year) {
        return None;
    }
    let number = |part: &&str| {
        let month = MONTHS.iter().position(|month| month == part);
        month.map(|month| month + 1).or_else(|| part.parse().ok())
    };
    let rest: Vec<usize> = rest.iter().map(number).collect::<Option<_>>()?;
    let year = format!("{sign}{year:04}");
    match rest[..] {
        [] => Some(year),
        [month @ 1..=12] => Some(format!("{year}-{month:02}")),
        [month @ 1..=12, day @ 1..=31] => Some(format!("{year}-{month:02}-{day:02}")),
        _ => None,
    }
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
        let about = About::of_work(&rows, [].iter());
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
        let about = About::of_work(&[author, series, book], [].iter());
        assert_eq!(about.values("award"), ["Hearth Award"]);
        assert_eq!(about.links().count(), 0);
    }

    fn person(site: &str, born: &str, died: &str) -> Row {
        let mut person = row(site, &[("born", born, "", 1), ("died", died, "", 1)]);
        person.kind = Kind::Author;
        person.url = format!("https://{site}.example/{born}");
        person
    }

    #[test]
    fn records_of_someone_born_in_another_year_stay_off_an_author() {
        let rows = [
            person("wikidata", "1931-02-03", "2020-05-06"),
            person("fantlab", "1952-07-08", ""),
            person("goodreads", "1952-07-08", ""),
        ];
        let known = About::of_author(&rows, Some(1952), [].iter());
        assert_eq!(
            (known.value("born"), known.value("died")),
            (Some("1952-07-08"), None)
        );
        let source = known.first("born").map(|fact| fact.source.as_str());
        assert!(source.is_some_and(|source| source.ends_with(".example/1952-07-08")));
        let guessed = About::of_author(&rows, None, [].iter());
        assert_eq!(guessed.value("died"), None, "most records agree on 1952");
        assert_eq!(guessed.sources().count(), 2);
    }

    #[test]
    fn dates_have_one_form() {
        for (stated, shown) in [
            ("1478-02-07", "1478-02-07"),
            ("1564-04", "1564-04"),
            ("712", "0712"),
            ("-484", "-0484"),
            ("43 BCE", "-0043"),
            ("9 October 552 BCE", "-0552-10-09"),
            ("December 868", "0868-12"),
            ("19 August 14 CE", "0014-08-19"),
        ] {
            assert_eq!(date(stated).as_deref(), Some(shown), "{stated}");
        }
        for unclear in
            ["unknown value", "40s", "4. century BCE", "April 20", "27", "1950-13", ""]
        {
            assert_eq!(date(unclear), None, "{unclear}");
        }
    }

    #[test]
    fn broken_letters_and_unknown_results_stay_off() {
        let mut person = person("isfdb", "1469-05-03", "");
        let mut add = |field: &str, value: &str, detail: &str| {
            let (field, value, detail) = (field.into(), value.into(), detail.into());
            person.facts.push(Said { field, value, detail, sites: 1 });
        };
        add("legal_name", "Machiavelli, Niccol\u{fffd}", "");
        add("award", "Lantern Prize", "won Publikumspreis");
        add("award", "Harbour Prize", "praised 1988");
        let about = About::of_author(&[person], None, [].iter());
        assert_eq!(about.value("legal_name"), None);
        let awards = about.all("award").map(|fact| (fact.detail.as_str(), fact.year));
        assert_eq!(awards.collect::<Vec<_>>(), [("won", None), ("", Some(1988))]);
    }

    #[test]
    fn a_single_field_shows_one_value() {
        let rows = [person("fantlab", "1952-07-08", ""), person("wikidata", "1952", "")];
        let about = About::of_author(&rows, None, [].iter());
        assert_eq!(about.all("born").count(), 1);
    }

    #[test]
    fn removing_the_link_of_a_record_detaches_it() {
        let rows = [person("wikidata", "1931-02-03", "2020-05-06")];
        let removal = Edit {
            field: "link".into(),
            value: rows[0].url.clone(),
            removed: true,
            ..Edit::default()
        };
        let about = About::of_author(&rows, None, [removal].iter());
        assert_eq!((about.value("died"), about.sources().count()), (None, 0));
    }

    #[test]
    fn removing_a_single_value_uncovers_no_other() {
        let mut first = person("isfdb", "1952", "");
        first.facts.push(Said {
            field: "deathplace".into(),
            value: "Old Harbour".into(),
            detail: String::new(),
            sites: 2,
        });
        let mut second = person("wikidata", "1952", "");
        second.facts[0].value = "1952-01-01".into();
        let cliffside =
            Said { value: "Cliffside".into(), sites: 1, ..first.facts[2].clone() };
        second.facts.push(cliffside);
        let removal = Edit {
            field: "deathplace".into(),
            value: "Old Harbour".into(),
            removed: true,
            ..Edit::default()
        };
        let rows = [first, second];
        let about = || About::of_author(&rows, None, [].iter());
        assert_eq!(about().value("deathplace"), Some("Old Harbour"));
        let removed = about().edited(AUTHOR, [removal.clone()].iter());
        assert_eq!(removed.value("deathplace"), None);
        let corrected =
            Edit { value: "New Harbour".into(), removed: false, ..removal.clone() };
        let about = about().edited(AUTHOR, [removal, corrected].iter());
        assert_eq!(about.value("deathplace"), Some("New Harbour"), "a correction shows");
    }

    #[test]
    fn awards_with_a_category_keep_their_year() {
        let facts = [
            ("award", "Lantern Prize", "won 1988 Best Novel", 1),
            ("award", "Harbour List", "won", 1),
        ];
        let about = About::of_work(&[row("isfdb", &facts)], [].iter());
        let awards = about.all("award").map(|fact| (fact.detail.as_str(), fact.year));
        assert_eq!(awards.collect::<Vec<_>>(), [("won", Some(1988)), ("won", None)]);
        let added = Edit {
            field: "award".into(),
            value: "Glass Medal".into(),
            detail: "won".into(),
            year: Some(1999),
            ..Edit::default()
        };
        let about = about.edited(WORK, [added].iter());
        assert_eq!(about.first("award").unwrap().year, Some(1999));
    }

    #[test]
    fn an_award_won_in_two_years_is_kept_twice() {
        let facts = [
            ("award", "Lantern Prize", "won 1988 Best Novel", 1),
            ("award", "Lantern Prize", "won 1988 Best Story", 1),
            ("award", "Lantern Prize", "won 1991", 1),
        ];
        let about = About::of_work(&[row("isfdb", &facts)], [].iter());
        let years = about.all("award").map(|fact| fact.year);
        assert_eq!(years.collect::<Vec<_>>(), [Some(1988), Some(1991)]);
    }

    #[test]
    fn only_web_addresses_are_links() {
        let rows = [row(
            "wikidata",
            &[("website", "javascript:x", "", 1), ("website", "https://a.org/", "", 1)],
        )];
        let about = About::of_work(&rows, [].iter());
        assert_eq!(about.links().collect::<Vec<_>>(), [("Website", "https://a.org/")]);
    }
}
