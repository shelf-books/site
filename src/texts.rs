// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use crate::data;
use intl_pluralrules::{PluralCategory, PluralRuleType, PluralRules};
use serde_json::{Map, Value, json};
use std::{collections::BTreeMap, sync::LazyLock};
use unic_langid::LanguageIdentifier;

include!(concat!(env!("OUT_DIR"), "/texts.rs"));

const ENGLISH: &str = "en";
const COUNTRY_AND_STATE: &str = "Georgia";
/// Its towns are named like countries: Lebanon, Mexico, Cuba.
const UNITED_STATES: [&str; 3] = ["United States", "United States of America", "USA"];

static LANGUAGES: LazyLock<BTreeMap<&str, Language>> = LazyLock::new(|| {
    let languages = FILES.iter();
    languages
        .map(|&(code, texts, names)| (code, Language::new(code, texts, names)))
        .collect()
});

type Entries = BTreeMap<String, String>;

struct Language {
    code: &'static str,
    entries: Entries,
    names: Entries,
    plurals: PluralRules,
}

impl Language {
    fn new(code: &'static str, texts: &str, names: &str) -> Language {
        let language: LanguageIdentifier = code.parse().expect("codes are valid");
        let plurals = PluralRules::create(language, PluralRuleType::CARDINAL);
        Language {
            code,
            entries: serde_json::from_str(texts).expect("texts are strings"),
            names: serde_json::from_str(names).expect("names are strings"),
            plurals: plurals.expect("languages have plural rules"),
        }
    }
}

/// The texts of the site in one language, English where a translation is missing.
#[derive(Clone, Copy)]
pub struct Texts(&'static Language);

impl Default for Texts {
    fn default() -> Texts {
        Texts::of(ENGLISH)
    }
}

impl Texts {
    pub fn of(code: &str) -> Texts {
        let language = LANGUAGES.get(code).unwrap_or_else(|| &LANGUAGES[ENGLISH]);
        Texts(language)
    }

    pub fn code(&self) -> &'static str {
        self.0.code
    }

    pub fn direction(&self) -> &'static str {
        if ["ar", "he"].contains(&self.code()) { "rtl" } else { "ltr" }
    }

    fn find(&self, key: &str) -> Option<&'static str> {
        let own = self.0.entries.get(key);
        own.or_else(|| LANGUAGES[ENGLISH].entries.get(key)).map(String::as_str)
    }

    pub fn get(&self, key: &str) -> &'static str {
        self.find(key).unwrap_or_default()
    }

    pub fn with(&self, key: &str, value: &str) -> String {
        self.get(key).replace("%s", value)
    }

    /// With the numbers of books and authors for `%b` and `%a`.
    pub fn sized(&self, text: &str) -> String {
        let [books, authors] = data::size().map(|count| self.rounded(count));
        text.replace("%b", &books).replace("%a", &authors)
    }

    pub fn rounded(&self, count: usize) -> String {
        let unit = 10usize.pow(count.max(1).ilog10().saturating_sub(2));
        self.number(count / unit * unit)
    }

    /// What stands before and after the value, for values that are links.
    pub fn around(&self, key: &str) -> (&'static str, &'static str) {
        self.get(key).split_once("%s").unwrap_or_default()
    }

    pub fn count(&self, key: &str, count: usize) -> String {
        let form = match self.0.plurals.select(count) {
            Ok(PluralCategory::ZERO) => "zero",
            Ok(PluralCategory::ONE) => "one",
            Ok(PluralCategory::TWO) => "two",
            Ok(PluralCategory::FEW) => "few",
            Ok(PluralCategory::MANY) => "many",
            _ => "other",
        };
        let own = self.0.entries.get(&format!("{key}#{form}")).map(String::as_str);
        let text = own.unwrap_or_else(|| self.get(&format!("{key}#other")));
        text.replace("%d", &self.number(count))
    }

    pub fn number(&self, number: usize) -> String {
        let separator = match self.code() {
            "ar" | "en" | "he" | "hi" | "ja" | "ko" | "te" | "zh" => ",",
            "ca" | "da" | "de" | "el" | "es" | "hr" | "it" | "nl" | "pt" | "ro"
            | "sr" | "tr" => ".",
            _ => "\u{a0}",
        };
        let digits = number.to_string();
        let groups = digits.as_bytes().rchunks(3).rev();
        let groups = groups.map(|group| String::from_utf8_lossy(group).into_owned());
        groups.collect::<Vec<_>>().join(separator)
    }

    pub fn language(&self, code: &str) -> &'static str {
        self.find(&format!("language_{code}")).unwrap_or("Other")
    }

    /// The name of an occupation, country, language or form, as it is if unknown.
    pub fn name<'a>(&self, name: &'a str) -> &'a str {
        self.0.names.get(name).map_or(name, String::as_str)
    }

    pub fn capitalized(&self, name: &str) -> String {
        let mut letters = self.name(name).chars();
        let first = letters.next().into_iter().flat_map(char::to_uppercase);
        first.chain(letters).collect()
    }

    pub fn place(&self, place: &str) -> String {
        if place.ends_with(COUNTRY_AND_STATE) {
            return place.to_string();
        }
        let translated = |part| {
            let name = str::strip_prefix(part, "The ").unwrap_or(part);
            Some(self.name(name)).filter(|found| *found != name).unwrap_or(part)
        };
        match place.rsplit_once(", ") {
            Some((town, country))
                if UNITED_STATES.iter().any(|end| country.ends_with(end)) =>
            {
                format!("{town}, {}", translated(country))
            }
            _ => place.split(", ").map(translated).collect::<Vec<_>>().join(", "),
        }
    }

    pub fn date(&self, day: &str, month: usize, year: &str) -> String {
        let month = self.get(&format!("month_{month}"));
        let date = self.get("date").replace("%1$s", day);
        date.replace("%2$s", month).replace("%3$s", year)
    }
}

/// The languages besides English, for pages that follow the one of the visitor.
pub fn codes() -> String {
    let codes = LANGUAGES.keys().copied().filter(|code| *code != ENGLISH);
    codes.collect::<Vec<_>>().join(" ")
}

/// Translations by their English text, which is what such a page has.
pub fn by_english(code: &str) -> Option<Map<String, Value>> {
    let language = LANGUAGES.get(code)?;
    let (own, default) = (Texts(language), Texts::default());
    let english = &LANGUAGES[ENGLISH].entries;
    let pairs = language.entries.iter().filter_map(|(key, text)| {
        let plain = !key.contains('#') && !key.starts_with("language_");
        let english = english.get(key).filter(|_| plain)?;
        Some((default.sized(english), json!(own.sized(text))))
    });
    Some(pairs.collect())
}

/// All texts as `/translate` reads them.
pub fn project() -> Value {
    let texts = LANGUAGES[ENGLISH].entries.iter();
    let texts = texts.map(|(key, text)| json!({ "key": key, "text": text }));
    let languages = LANGUAGES.iter().filter(|(code, _)| **code != ENGLISH);
    let languages = languages.map(|(code, language)| (*code, &language.entries));
    json!({
        "texts": texts.collect::<Vec<_>>(),
        "languages": languages.collect::<BTreeMap<_, _>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::BTreeSet, fs};

    const CALLS: [&str; 4] = ["get", "with", "around", "count"];
    const COMPOSED: [&str; 4] = ["detail_", "format_", "language_", "month_"];

    fn used_keys() -> BTreeSet<String> {
        let folders = ["templates", "src", "src/pages"].into_iter();
        let files = folders.flat_map(|folder| fs::read_dir(folder).unwrap());
        let files = files.map(|file| file.unwrap().path()).filter(|path| path.is_file());
        let code: String = files.map(|path| fs::read_to_string(path).unwrap()).collect();
        let mut keys = BTreeSet::new();
        for call in CALLS {
            let start = format!("texts.{call}(\"");
            let calls = code.split(&start).skip(1);
            keys.extend(calls.map(|rest| rest.split('"').next().unwrap().to_string()));
        }
        keys
    }

    const LOOKED_UP: [&str; 5] = ["edit_", "field_", "message_", "option_", "translate_"];

    fn scripts() -> String {
        let files = ["edit.js", "translate.js", "mine.js", "common.js", "api.js"];
        let files =
            files.map(|name| fs::read_to_string(format!("static/{name}")).unwrap());
        files.concat().replace("\\'", "'")
    }

    /// Scripts look texts up by the English text.
    #[test]
    fn scripts_use_texts_that_exist() {
        let texts: BTreeSet<_> = LANGUAGES[ENGLISH].entries.values().collect();
        let scripts = scripts().replace("',", "')");
        let said = scripts.split("say('").skip(1);
        let said = said.map(|rest| rest.split("')").next().unwrap());
        let unknown: Vec<_> =
            said.filter(|text| !texts.contains(&text.to_string())).collect();
        assert!(unknown.is_empty(), "missing in en.json: {unknown:?}");
    }

    #[test]
    fn texts_looked_up_are_still_written_like_that() {
        let sources = ["edits.rs", "edits/rules.rs", "edits/translations.rs"];
        let sources = [&sources[..], &["edits/edit.schema.json"]].concat();
        let sources =
            sources.iter().map(|name| fs::read_to_string(format!("src/{name}")));
        let sources: String = sources.map(Result::unwrap).collect();
        let (scripts, used) = (scripts(), used_keys());
        let is_written = |text: &str| {
            sources.contains(&format!("\"{text}\""))
                || scripts.contains(&format!("'{text}'"))
                || scripts.contains(&format!(" {text}: "))
        };
        let entries = LANGUAGES[ENGLISH].entries.iter().filter(|(key, text)| {
            let is_looked_up = LOOKED_UP.iter().any(|start| key.starts_with(start));
            is_looked_up && !used.contains(*key) && !is_written(text)
        });
        assert_eq!(entries.collect::<Vec<_>>(), [], "not in use");
    }

    #[test]
    fn pages_use_texts_that_exist() {
        let entries = LANGUAGES[ENGLISH].entries.keys();
        let known = entries.map(|key| key.split('#').next().unwrap().to_string());
        let known: BTreeSet<String> = known.collect();
        let used = used_keys();
        let unknown: Vec<_> = used.difference(&known).collect();
        assert!(unknown.is_empty(), "missing in en.json: {unknown:?}");
        let unused = known.difference(&used).filter(|key| {
            let mut composed = COMPOSED.iter().chain(&LOOKED_UP);
            *key != "date" && !composed.any(|start| key.starts_with(start))
        });
        assert_eq!(unused.collect::<Vec<_>>(), Vec::<&String>::new(), "not in use");
    }

    #[test]
    fn counts_follow_the_language() {
        let count = |code, count| Texts::of(code).count("books_count", count);
        assert_eq!([count("en", 1), count("en", 1234567)], ["1 book", "1,234,567 books"]);
        assert_eq!([count("de", 1), count("de", 1234)], ["1 Buch", "1.234 Bücher"]);
        assert_eq!(
            [count("pl", 1), count("pl", 22), count("pl", 25)],
            ["1 książka", "22 książki", "25 książek"]
        );
        assert_eq!(count("ja", 2), "2冊");
    }

    #[test]
    fn large_counts_are_rounded_down() {
        let rounded = |count| Texts::of("de").rounded(count);
        assert_eq!([0, 999, 4699].map(rounded), ["0", "999", "4.690"]);
        assert_eq!(rounded(13_819_451), "13.800.000");
    }

    #[test]
    fn names_follow_the_language() {
        let (german, english) = (Texts::of("de"), Texts::of("en"));
        assert_eq!(german.name("political scientist"), "Politikwissenschaftler");
        assert_eq!(german.name("Hogwarts"), "Hogwarts");
        assert_eq!(german.name("listed"), "auf der Liste");
        assert_eq!(Texts::of("es").capitalized("poet"), "Poeta");
        assert_eq!([german.name("en"), english.name("en")], ["Englisch", "English"]);
        assert_eq!(english.capitalized("writer"), "Writer");
    }

    #[test]
    fn places_follow_the_language() {
        let place = |place| Texts::of("de").place(place);
        assert_eq!(place("Yate, The United Kingdom"), "Yate, Vereinigtes Königreich");
        assert_eq!(place("Rome, Italy"), "Rom, Italien");
        assert_eq!(place("Lebanon, Ohio, USA"), "Lebanon, Ohio, Vereinigte Staaten");
        assert_eq!(place("Atlanta, Georgia"), "Atlanta, Georgia");
        assert_eq!(place("The Hague, Netherlands"), "The Hague, Niederlande");
        let english = Texts::of("en").place("Boston, The United States");
        assert_eq!(english, "Boston, The United States");
    }

    #[test]
    fn unknown_languages_are_english() {
        let texts = Texts::of("xx");
        assert_eq!((texts.code(), texts.get("search")), ("en", "Search"));
        assert_eq!(texts.language("xx"), "Other");
        assert!(by_english("xx").is_none());
    }
}
