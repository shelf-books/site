// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

//! Which books to read next, from what the books of a reader have in common with others
//! and few books share. Shelf for Android has the same in `Recommend.kt`; both are checked
//! by `tests/recommend.json`, so change them together.

use crate::{Snapshot, views::Suggested};
use books::words::tokenize;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::HashSet;

/// Only the best known books of a language are suggested: little is known about others,
/// and every phone has these.
const DEPTH: u32 = 20_000;
const SEEDS: usize = 24;
const CANDIDATES: usize = 300;
const YOUNG: [&str; 3] = ["picture-book", "childrens", "middle-grade"];
/// The weight of a tag that 3 % of the books have.
const TELLING: f64 = 12.0;
/// Categories of tags that say too little to be a reason.
const VAGUE: [&str; 3] = ["form", "audience", "accolade"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize)]
pub enum State {
    Read,
    Reading,
    Want,
    Abandoned,
    #[default]
    Unread,
}

/// A book of the reader. A rating of 0 is none.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Reading {
    pub id: u32,
    pub state: State,
    pub rating: u8,
    pub dismissed: bool,
    pub time: i64,
}

impl Reading {
    /// From -1 to 1. Above 0 more like it are welcome.
    pub fn liking(&self) -> f64 {
        match (self.dismissed, self.rating, self.state) {
            (true, ..) => -0.6,
            (_, 1.., _) => (f64::from(self.rating) - 2.5) / 2.5,
            (.., State::Read) => 0.6,
            (.., State::Reading) => 0.7,
            (.., State::Want) => 0.4,
            (.., State::Abandoned) => -0.4,
            (.., State::Unread) => 0.3,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Title {
    pub id: u32,
    pub title: String,
    pub authors: Vec<u32>,
    pub year: u32,
    pub editions: u32,
    /// A study guide, a set of several books or one in another language.
    pub is_unfit: bool,
}

/// The books of one language, by their place from the most to the least read.
pub trait Source {
    /// Slug and category of each tag.
    fn tags(&self) -> Vec<(&str, &str)>;
    /// Ascending places of the books with a tag.
    fn tagged(&self, tag: u32) -> &[u32];
    fn count(&self) -> u32;
    fn at(&self, place: u32) -> Title;
    fn find(&self, id: u32) -> Option<Title>;
    fn tags_of(&self, id: u32) -> Vec<u32>;
    /// Name and books of the series of a book, in reading order.
    fn series(&self, id: u32) -> Option<(String, Vec<u32>)>;
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Reason {
    /// The next book of a series after a book of the reader.
    Next { series: String, after: u32 },
    /// Shares tags, the rarest first, with a book of the reader.
    Alike { to: u32, tags: Vec<String> },
    /// Shares the first tag with the first and the second with the second of two books of
    /// the reader that have little in common.
    Joins { both: [u32; 2], tags: [String; 2] },
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct Suggestion {
    pub id: u32,
    pub reason: Reason,
}

struct Known {
    title: Title,
    liking: f64,
    tags: Vec<u32>,
    length: f64,
    is_young: bool,
    is_true: bool,
}

/// How well a candidate fits, and the one or two books of the reader it fits to.
struct Match {
    score: f64,
    best: usize,
    second: Option<usize>,
    /// How much it is like a book that is already suggested.
    near: f64,
}

/// What must not be suggested: books of the reader and what is suggested already, other
/// editions of them, books about them and more of their authors.
#[derive(Default)]
struct Taken {
    ids: HashSet<u32>,
    authors: HashSet<u32>,
    names: HashSet<String>,
}

impl Taken {
    fn add(&mut self, title: &Title) {
        self.ids.insert(title.id);
        self.authors.extend(&title.authors);
        self.names.insert(main_title(&title.title));
    }

    fn has(&self, title: &Title) -> bool {
        self.ids.contains(&title.id)
            || title.authors.iter().any(|author| self.authors.contains(author))
            || self.is_named(&title.title)
    }

    fn is_named(&self, title: &str) -> bool {
        let (main, words) = (main_title(title), spaced(title));
        let is_in =
            |part: &str, whole: &str| part.trim().contains(' ') && whole.contains(part);
        self.names.contains(&main)
            || self.names.iter().any(|name| is_in(name, &words) || is_in(&main, name))
    }
}

struct Shelf<'a> {
    source: &'a dyn Source,
    tags: Vec<(&'a str, &'a str)>,
    lists: Vec<&'a [u32]>,
    weights: Vec<f64>,
    count: usize,
}

impl<'a> Shelf<'a> {
    fn new(source: &'a dyn Source) -> Shelf<'a> {
        let (tags, count) = (source.tags(), source.count().min(DEPTH));
        let lists = (0..tags.len() as u32).map(|tag| {
            let list = source.tagged(tag);
            &list[..list.partition_point(|&place| place < count)]
        });
        let lists: Vec<&[u32]> = lists.collect();
        let weights = tags.iter().zip(&lists).map(|((_, category), list)| {
            if list.is_empty() || VAGUE.contains(category) {
                return 0.0;
            }
            (f64::from(count) / list.len() as f64).ln().powi(2)
        });
        let weights = weights.collect();
        Shelf { source, tags, lists, weights, count: count as usize }
    }

    fn weight(&self, tag: u32) -> f64 {
        self.weights[tag as usize]
    }

    fn known(&self, title: Title, liking: f64) -> Known {
        let mut tags = self.source.tags_of(title.id);
        tags.sort_unstable();
        let has = |slugs: &[&str]| {
            tags.iter().any(|&tag| slugs.contains(&self.tags[tag as usize].0))
        };
        let is_young = has(&YOUNG);
        let is_true = has(&["nonfiction"]) && !has(&["fiction"]);
        let length = tags.iter().map(|&tag| self.weight(tag)).sum::<f64>().sqrt();
        Known { title, liking, tags, length, is_young, is_true }
    }

    /// The places of the books whose tags are most like those of any liked book.
    fn candidates(&self, liked: &[Known]) -> Vec<u32> {
        let mut lengths = vec![0.0; self.count];
        for tag in 0..self.tags.len() as u32 {
            self.add_weight(tag, &mut lengths);
        }
        let each = (CANDIDATES / (liked.len() + 1)).max(30);
        let mut found = Vec::new();
        for book in liked {
            let mut shared = vec![0.0; self.count];
            book.tags.iter().for_each(|&tag| self.add_weight(tag, &mut shared));
            let places = (0..self.count).filter(|&place| shared[place] > 0.0);
            let nearness = |place: usize| shared[place] / lengths[place].sqrt();
            let mut places: Vec<(f64, usize)> =
                places.map(|place| (nearness(place), place)).collect();
            places.sort_unstable_by(|one, other| {
                other.0.total_cmp(&one.0).then(one.1.cmp(&other.1))
            });
            found.extend(places.iter().take(each).map(|&(_, place)| place as u32));
        }
        found.sort_unstable();
        found.dedup();
        found
    }

    fn add_weight(&self, tag: u32, sums: &mut [f64]) {
        for &place in self.lists[tag as usize] {
            sums[place as usize] += self.weight(tag);
        }
    }

    fn likeness(&self, one: &Known, other: &Known) -> f64 {
        let shared = one.tags.iter().filter(|tag| other.tags.contains(tag));
        let shared: f64 = shared.map(|&tag| self.weight(tag)).sum();
        // One rare tag says more than many that everything has.
        let tags =
            shared / (one.length * other.length).max(1.0) * shared / (shared + TELLING);
        let years = match (one.title.year, other.title.year) {
            (0, _) | (_, 0) => 0.7,
            (one, other) => (-0.4 * (age(one) - age(other)).abs()).exp(),
        };
        let audience = if one.is_young == other.is_young { 1.0 } else { 0.3 };
        let truth = if one.is_true == other.is_true { 1.0 } else { 0.6 };
        tags * years * audience * truth
    }

    fn fit(&self, book: &Known, liked: &[Known], disliked: &[Known]) -> Match {
        let likeness = |own: &Known| own.liking * self.likeness(own, book);
        let likes: Vec<f64> = liked.iter().map(likeness).collect();
        let best = highest(&likes);
        // A second book counts the more, the less it is like the first.
        let others = liked.iter().zip(&likes).enumerate().map(|(place, (own, like))| {
            let kinship = self.likeness(&liked[best], own);
            if place == best { 0.0 } else { like * (1.0 - kinship).max(0.0) }
        });
        let others: Vec<f64> = others.collect();
        let second = highest(&others);
        let dislike = disliked.iter().map(likeness).fold(0.0, f64::max);
        // Good books are printed again and again, while many read bad ones for a year.
        let editions = book.title.editions.min(100);
        let quality = 0.2 + 0.8 * f64::from(1 + editions).ln() / 101f64.ln();
        let score = (likes[best] + 0.6 * others[second] - 0.5 * dislike) * quality;
        let second = Some(second).filter(|&place| others[place] > likes[best] / 4.0);
        Match { score, best, second, near: 0.0 }
    }

    /// The tags two books share, the rarest first.
    fn shared(&self, one: &Known, other: &Known) -> Vec<u32> {
        let tags = one.tags.iter().copied();
        let is_shared = |tag: &u32| other.tags.contains(tag) && self.weight(*tag) > 0.0;
        let mut tags: Vec<u32> = tags.filter(is_shared).collect();
        tags.sort_by(|&one, &other| self.weight(other).total_cmp(&self.weight(one)));
        tags
    }

    /// None if a book has nothing in common with the best one.
    fn reason(
        &self,
        book: &Known,
        best: &Known,
        second: Option<&Known>,
    ) -> Option<Reason> {
        let slug = |tag: u32| self.tags[tag as usize].0.to_string();
        let shared = self.shared(book, best);
        let others = second.map(|second| self.shared(book, second)).unwrap_or_default();
        let &one = shared.first()?;
        if let (Some(&other), Some(second)) = (others.first(), second)
            && !others.contains(&one)
            && !shared.contains(&other)
            && self.weight(one).min(self.weight(other)) > TELLING
        {
            return Some(Reason::Joins {
                both: [best.title.id, second.title.id],
                tags: [slug(one), slug(other)],
            });
        }
        let tags = shared.into_iter().take(3).map(slug).collect();
        Some(Reason::Alike { to: best.title.id, tags })
    }

    /// The first volume if the book is a later one.
    fn opening(&self, title: &Title) -> Option<Title> {
        match self.source.series(title.id) {
            Some((_, volumes)) => self.source.find(*volumes.first()?),
            None => Some(title.clone()),
        }
    }
}

/// The place of the first of the highest values.
fn highest(values: &[f64]) -> usize {
    (0..values.len()).fold(
        0,
        |best, place| {
            if values[place] > values[best] { place } else { best }
        },
    )
}

/// Books of the same time are nearer the longer ago it is.
fn age(year: u32) -> f64 {
    f64::from(2040u32.saturating_sub(year).max(10)).ln()
}

fn spaced(text: &str) -> String {
    format!(" {} ", tokenize(text).join(" "))
}

fn main_title(title: &str) -> String {
    spaced(title.split([':', ';', '(', '/']).next().unwrap_or_default())
}

/// The book after the last read one of a series.
fn next_volume(
    source: &dyn Source,
    reading: &Reading,
    own: &Taken,
) -> Option<Suggestion> {
    let is_read = [State::Read, State::Reading].contains(&reading.state);
    let is_liked = is_read && reading.liking() > 0.0;
    let (series, volumes) = source.series(reading.id).filter(|_| is_liked)?;
    let last = volumes.iter().rposition(|id| own.ids.contains(id))?;
    let next = source.find(*volumes.get(last + 1)?).filter(|next| !next.is_unfit)?;
    // Series of a publisher have books of many authors and no order.
    let is_story = volumes
        .iter()
        .filter_map(|&id| source.find(id))
        .all(|title| title.authors.iter().any(|author| next.authors.contains(author)));
    let reason = Reason::Next { series, after: reading.id };
    let is_next = is_story && volumes[last] == reading.id;
    is_next.then_some(Suggestion { id: next.id, reason })
}

/// The best `limit` books, the best first. The order of `readings` does not matter.
pub fn recommend(
    source: &dyn Source,
    readings: &[Reading],
    limit: usize,
) -> Vec<Suggestion> {
    let mut taken = Taken::default();
    let own = readings.iter().filter_map(|reading| {
        let title = source.find(reading.id)?;
        taken.add(&title);
        Some((Reading { id: title.id, ..reading.clone() }, title))
    });
    let mut own: Vec<(Reading, Title)> = own.collect();
    own.sort_by_key(|(reading, _)| (Reverse(reading.time), reading.id));
    let next = own.iter().filter_map(|(reading, _)| next_volume(source, reading, &taken));
    let mut suggestions: Vec<Suggestion> = next.take(limit.div_ceil(4)).collect();

    let likings = own.into_iter().enumerate().map(|(place, (reading, title))| {
        let recency = 0.5 + 0.5 * 0.5f64.powf(place as f64 / 20.0);
        (reading.liking() * recency, title)
    });
    let mut likings: Vec<(f64, Title)> = likings.collect();
    likings.sort_by(|one, other| other.0.abs().total_cmp(&one.0.abs()));

    let shelf = Shelf::new(source);
    let known = |is_liked: bool| -> Vec<Known> {
        let some = likings.iter().filter(|(liking, _)| (*liking > 0.0) == is_liked);
        let some = some.take(SEEDS);
        some.map(|(liking, title)| shelf.known(title.clone(), liking.abs())).collect()
    };
    let (liked, disliked) = (known(true), known(false));
    if liked.is_empty() {
        return suggestions;
    }
    let titles = shelf.candidates(&liked).into_iter().map(|place| source.at(place));
    let books = titles.filter(|title| !title.is_unfit && !taken.has(title));
    let books: Vec<Known> = books.map(|title| shelf.known(title, 0.0)).collect();
    let matches = books.iter().map(|book| shelf.fit(book, &liked, &disliked));
    let mut matches: Vec<Match> = matches.collect();

    let mut used = vec![0; liked.len()];
    while suggestions.len() < limit {
        let least = used.iter().min().copied().unwrap_or(0);
        let values = matches.iter().map(|one| {
            let turn = 0.75f64.powi(used[one.best] - least);
            one.score * turn * (1.0 - 0.6 * one.near.min(1.0))
        });
        let place = highest(&values.collect::<Vec<f64>>());
        let Some(chosen) = matches.get_mut(place).filter(|one| one.score > 0.0) else {
            break;
        };
        chosen.score = 0.0;
        let (best, second) = (chosen.best, chosen.second.map(|second| &liked[second]));
        let title = shelf.opening(&books[place].title);
        let Some(title) = title.filter(|title| !title.is_unfit && !taken.has(title))
        else {
            continue;
        };
        let book = shelf.known(title, 0.0);
        let Some(reason) = shelf.reason(&book, &liked[best], second) else { continue };
        used[best] += 1;
        taken.add(&book.title);
        suggestions.push(Suggestion { id: book.title.id, reason });
        for (one, other) in matches.iter_mut().zip(&books) {
            one.near = one.near.max(shelf.likeness(&book, other));
        }
    }
    suggestions
}

/// The books of a snapshot in one language.
pub struct InLanguage<'a> {
    pub snapshot: &'a Snapshot,
    pub language: u8,
}

impl InLanguage<'_> {
    pub fn number(&self, id: u32) -> Option<u32> {
        let group = self.snapshot.books.group(self.snapshot.current_work(id)?)?;
        Some(self.snapshot.books.shown(group, Some(self.language)))
    }

    /// Up to `limit` books of the language with their reasons.
    pub fn suggested(&self, readings: &[Reading], limit: usize) -> Vec<Suggested> {
        let suggestions = recommend(self, readings, limit).into_iter();
        let suggested = suggestions.filter_map(|Suggestion { id, reason }| {
            let book = self.snapshot.book(self.number(id)?);
            Some(Suggested { book, reason: Some(reason) })
        });
        suggested.collect()
    }

    fn title(&self, number: u32) -> Title {
        let (edition, card) = self.snapshot.card(number);
        let id = self.snapshot.id(edition);
        let is_merged = self.snapshot.edits.merged_into(crate::Kind::Work, id).is_some();
        let authors = self.snapshot.authors(edition, &card).into_iter();
        Title {
            id,
            title: card.title.to_string(),
            authors: authors.map(|(author, _)| author).collect(),
            year: self.snapshot.year(edition).into(),
            editions: edition.editions().into(),
            is_unfit: edition.is_companion()
                || is_merged
                || edition.language != self.language,
        }
    }
}

impl Source for InLanguage<'_> {
    fn tags(&self) -> Vec<(&str, &str)> {
        let language = &self.snapshot.books.languages[usize::from(self.language)];
        let tags = language.tags.iter();
        tags.map(|tag| (tag.slug.as_str(), tag.category.as_str())).collect()
    }

    fn tagged(&self, tag: u32) -> &[u32] {
        let language = &self.snapshot.books.languages[usize::from(self.language)];
        language.tag(tag).map_or(&[], |tag| self.snapshot.books.tagged(tag))
    }

    fn count(&self) -> u32 {
        self.snapshot.books.listed(self.language).len() as u32
    }

    fn at(&self, place: u32) -> Title {
        self.title(self.snapshot.books.listed(self.language)[place as usize])
    }

    fn find(&self, id: u32) -> Option<Title> {
        Some(self.title(self.number(id)?))
    }

    fn tags_of(&self, id: u32) -> Vec<u32> {
        let Some(number) = self.number(id) else { return Vec::new() };
        let books = &self.snapshot.books;
        let tags = books.card(books.edition(number)).tags.iter().copied().map(u32::from);
        tags.chain(books.details(number).themes).collect()
    }

    fn series(&self, id: u32) -> Option<(String, Vec<u32>)> {
        let edition = self.snapshot.books.edition(self.number(id)?);
        let series = self.snapshot.series_of(edition)?;
        // After a gap nobody knows which book comes next.
        let first = series.volumes.first()?.0;
        let volumes = series.volumes.iter().zip(first..);
        let volumes =
            volumes.take_while(|((position, _), expected)| position == expected);
        let volumes = volumes
            .map(|(volume, _)| volume)
            .map(|&(_, number)| self.snapshot.id(self.snapshot.books.edition(number)));
        Some((series.name.to_string(), volumes.collect()))
    }
}
