// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use super::{
    Edits, Outcome, Site, Submission, answer, check_origin, either, expired, guard,
    invalid, now, refused, saved,
};
use crate::texts;
use axum::{
    Router,
    body::Bytes,
    extract::{Path as Part, State},
    http::{HeaderMap, StatusCode, header},
    response::Response,
    routing::get,
};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};
use tokio::time::{MissedTickBehavior, interval};

const LOG: &str = "translations.log.jsonl";
const PROJECTS: [(&str, &str); 1] = [(
    "android",
    "https://raw.githubusercontent.com/shelf-books/android/translations/texts.json",
)];
const SITE: &str = "site";
const REFRESH: Duration = Duration::from_secs(600);
const MAX_TEXTS: usize = 200;
const MAX_WAITING: usize = 10_000;
const MAX_WAITING_PER_EDITOR: usize = 1500;
const SPARE_LETTERS: usize = 60;

type Texts = BTreeMap<String, String>;

#[derive(Deserialize, Serialize)]
struct Text {
    key: String,
    text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    limit: Option<usize>,
}

#[derive(Deserialize)]
struct Project {
    texts: Vec<Text>,
    languages: BTreeMap<String, Texts>,
}

#[derive(Clone, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(deny_unknown_fields)]
struct Place {
    project: String,
    language: String,
    key: String,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Status {
    Waiting,
    Taken,
    Dropped,
    Done,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct Line {
    added: u64,
    editor: String,
    #[serde(flatten)]
    place: Place,
    text: String,
    status: Status,
}

#[derive(Default)]
struct Log {
    read: usize,
    lines: BTreeMap<Place, Vec<Line>>,
}

pub struct Translations {
    file: PathBuf,
    projects: Mutex<HashMap<String, Project>>,
    log: Mutex<Log>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    project: String,
    language: String,
    texts: Texts,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Decision {
    place: Place,
    text: String,
    #[serde(default)]
    changed: Option<String>,
    take: bool,
}

pub fn router() -> Router<Arc<Edits>> {
    Router::new()
        .route("/translations", get(overview).post(submit))
        .route("/translations/queue", get(queue).post(decide))
        .route("/translations/{project}/accepted", get(accepted))
        .route("/translations/{project}/{language}", get(texts))
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Log {
    /// The last line about a text says what became of it.
    fn add(&mut self, line: Line) {
        let lines = self.lines.entry(line.place.clone()).or_default();
        lines.retain(|known| known.text != line.text);
        lines.push(line);
    }

    fn all(&self, status: Status) -> impl Iterator<Item = &Line> {
        self.lines.values().flatten().filter(move |line| line.status == status)
    }

    fn taken(&self, place: &Place) -> Option<&Line> {
        let mut lines = self.lines.get(place)?.iter().rev();
        lines.find(|line| line.status == Status::Taken)
    }
}

impl Translations {
    pub fn open(directory: &Path) -> Translations {
        Translations {
            file: directory.join(LOG),
            projects: Mutex::default(),
            log: Mutex::default(),
        }
    }

    /// Two servers share the file while one replaces the other.
    fn log(&self) -> io::Result<MutexGuard<'_, Log>> {
        let mut log = locked(&self.log);
        let size = fs::metadata(&self.file).map_or(0, |file| file.len() as usize);
        if size == log.read {
            return Ok(log);
        }
        let content = fs::read_to_string(&self.file)?;
        let new = content.get(log.read..).unwrap_or_default();
        for line in new.split_inclusive('\n').filter(|line| line.ends_with('\n')) {
            log.add(serde_json::from_str(line).map_err(io::Error::other)?);
            log.read += line.len();
        }
        Ok(log)
    }

    fn append(&self, lines: &[Line]) -> io::Result<()> {
        let mut content = String::new();
        for line in lines {
            content += &(serde_json::to_string(line).map_err(io::Error::other)? + "\n");
        }
        let mut file = OpenOptions::new().create(true).append(true).open(&self.file)?;
        file.write_all(content.as_bytes())?;
        file.sync_data()
    }

    /// Texts that reached the project are done, so later changes there stay.
    fn replace(&self, name: &str, project: Project) -> io::Result<()> {
        let is_done = |line: &&Line| {
            let texts = project.languages.get(&line.place.language);
            line.place.project == name
                && texts.and_then(|texts| texts.get(&line.place.key)) == Some(&line.text)
        };
        let done: Vec<Line> = self
            .log()?
            .all(Status::Taken)
            .filter(is_done)
            .map(|line| Line { added: now(), status: Status::Done, ..line.clone() })
            .collect();
        locked(&self.projects).insert(name.into(), project);
        if done.is_empty() { Ok(()) } else { self.append(&done) }
    }
}

pub async fn keep_projects(edits: Arc<Edits>) {
    let client = Client::builder().timeout(Duration::from_secs(60)).https_only(true);
    let client = client.build().expect("client is valid");
    let mut versions: HashMap<&str, String> = HashMap::new();
    let mut refresh = interval(REFRESH);
    refresh.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let site = serde_json::from_value(texts::project()).expect("own texts are valid");
    if let Err(error) = edits.translations.replace(SITE, site) {
        eprintln!("cannot write translations: {error}");
    }
    loop {
        refresh.tick().await;
        for (name, address) in PROJECTS {
            let known = versions.get(name).map_or("", String::as_str);
            match fetched(&client, address, known).await {
                Ok(Some((version, project))) => {
                    if let Err(error) = edits.translations.replace(name, project) {
                        eprintln!("cannot write translations: {error}");
                    }
                    versions.insert(name, version);
                }
                Ok(None) => {}
                Err(error) => eprintln!("cannot read the texts of {name}: {error}"),
            }
        }
    }
}

async fn fetched(
    client: &Client,
    address: &str,
    known: &str,
) -> reqwest::Result<Option<(String, Project)>> {
    let request = client.get(address).header(header::IF_NONE_MATCH, known);
    let response = request.send().await?.error_for_status()?;
    if response.status() == StatusCode::NOT_MODIFIED {
        return Ok(None);
    }
    let version = response.headers().get(header::ETAG);
    let version = version.and_then(|version| version.to_str().ok()).unwrap_or_default();
    let version = version.to_string();
    Ok(Some((version, response.json().await?)))
}

impl Project {
    /// Plural forms like `books#few` belong to the English `books#other`.
    fn source(&self, key: &str) -> Option<&Text> {
        let find = |key: &str| self.texts.iter().find(|text| text.key == key);
        if let Some(text) = find(key) {
            return Some(text);
        }
        let (name, form) = key.split_once('#')?;
        let is_form = ["zero", "one", "two", "few", "many"].contains(&form);
        is_form.then(|| find(&format!("{name}#other"))).flatten()
    }

    fn needed(&self) -> impl Iterator<Item = &Text> {
        let is_needed = |text: &&Text| !text.key.ends_with("#one");
        self.texts.iter().filter(is_needed)
    }

    fn flaw(&self, key: &str, text: &str) -> Option<String> {
        let Some(source) = self.source(key) else {
            return Some("this text is not in use any more".into());
        };
        let length = text.chars().count();
        let limit = source.limit.unwrap_or(source.text.chars().count() * 4);
        let limit = limit + if source.limit.is_some() { 0 } else { SPARE_LETTERS };
        let is_odd = |letter: char| {
            letter.is_control() && !(letter == '\n' && source.text.contains('\n'))
        };
        let is_new = |mark: &str| text.contains(mark) && !source.text.contains(mark);
        let (given, wanted) = (placeholders(text), placeholders(&source.text));
        let may_miss = ["#zero", "#one", "#two"].iter().any(|form| key.ends_with(form));
        let has_places = given == wanted || (may_miss && given.is_empty());
        if text.is_empty() || text.trim() != text {
            return Some("this is empty or has spaces around it".into());
        }
        if length > limit {
            return Some(format!("this has {length} letters, at most {limit} fit"));
        }
        if !has_places {
            return Some(format!("this needs {}", described(&wanted)));
        }
        if text.contains(is_odd) || ["<", "://", "www."].into_iter().any(is_new) {
            return Some("no links, markup or line breaks the English lacks".into());
        }
        None
    }
}

fn described(placeholders: &[String]) -> String {
    match placeholders.is_empty() {
        true => "no placeholder with %".into(),
        false => format!("exactly the placeholders {}", placeholders.join(", ")),
    }
}

/// `%s`, `%1$d` or `%%`, sorted, as other languages order them differently.
fn placeholders(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        let tail = &rest[start + 1..];
        let end = tail.find(|letter: char| !letter.is_ascii_digit() && letter != '$');
        let end = end.unwrap_or(tail.len());
        let kind = tail[end..].chars().next();
        let length = 1 + end + kind.map_or(0, char::len_utf8);
        found.push(rest[start..start + length].to_string());
        rest = &rest[start + length..];
    }
    found.sort();
    found
}

fn is_language(code: &str) -> bool {
    let (language, region) =
        code.split_once('-').map_or((code, None), |(one, two)| (one, Some(two)));
    let is_region = |region: &str| {
        region.len() == 2 && region.bytes().all(|byte| byte.is_ascii_uppercase())
    };
    (2..=3).contains(&language.len())
        && language.bytes().all(|byte| byte.is_ascii_lowercase())
        && language != "en"
        && region.is_none_or(is_region)
}

fn unknown_project() -> Response {
    refused(StatusCode::NOT_FOUND, "There is no such project, or it is loading.")
}

async fn overview(State(edits): Site) -> Response {
    either(counted(&edits.translations))
}

fn counted(translations: &Translations) -> Outcome {
    let log = saved(translations.log())?;
    let projects = locked(&translations.projects);
    let counts = projects.iter().map(|(name, project)| {
        let mut languages: BTreeMap<&str, usize> =
            project.languages.keys().map(|code| (code.as_str(), 0)).collect();
        for line in log.all(Status::Taken).filter(|line| line.place.project == *name) {
            languages.entry(&line.place.language).or_default();
        }
        for (code, count) in &mut languages {
            let texts = project.languages.get(*code);
            let is_done = |text: &&Text| {
                let place = Place {
                    project: name.clone(),
                    language: code.to_string(),
                    key: text.key.clone(),
                };
                texts.is_some_and(|texts| texts.contains_key(&text.key))
                    || log.taken(&place).is_some()
            };
            *count = project.needed().filter(is_done).count();
        }
        let counts = json!({ "total": project.needed().count(), "done": languages });
        (name.clone(), counts)
    });
    let counts: serde_json::Map<String, Value> = counts.collect();
    Ok(answer(StatusCode::OK, json!(counts)))
}

async fn texts(
    State(edits): Site,
    Part((project, language)): Part<(String, String)>,
) -> Response {
    either(shown(&edits.translations, &project, &language))
}

fn shown(translations: &Translations, name: &str, language: &str) -> Outcome {
    if !is_language(language) {
        return Err(refused(StatusCode::NOT_FOUND, "There is no such language."));
    }
    let log = saved(translations.log())?;
    let projects = locked(&translations.projects);
    let project = projects.get(name).ok_or_else(unknown_project)?;
    let mut translated = project.languages.get(language).cloned().unwrap_or_default();
    translated.extend(accepted_texts(&log, name).remove(language).unwrap_or_default());
    let body = json!({ "texts": project.texts, "translated": translated });
    Ok(answer(StatusCode::OK, body))
}

fn accepted_texts(log: &Log, project: &str) -> BTreeMap<String, Texts> {
    let mut languages: BTreeMap<String, Texts> = BTreeMap::new();
    for line in log.all(Status::Taken).filter(|line| line.place.project == project) {
        let texts = languages.entry(line.place.language.clone()).or_default();
        texts.insert(line.place.key.clone(), line.text.clone());
    }
    languages
}

async fn accepted(State(edits): Site, Part(project): Part<String>) -> Response {
    either(
        saved(edits.translations.log())
            .map(|log| answer(StatusCode::OK, json!(accepted_texts(&log, &project)))),
    )
}

async fn submit(State(edits): Site, headers: HeaderMap, body: Bytes) -> Response {
    either(suggested(&edits, &headers, &body))
}

fn suggested(edits: &Edits, headers: &HeaderMap, body: &[u8]) -> Outcome {
    check_origin(headers)?;
    let network = edits.network(headers)?;
    let submission: Submission = serde_json::from_slice(body).map_err(|_| invalid())?;
    let solved =
        guard::solution(&submission.token, &submission.batch, submission.counter);
    if !edits.guard.redeem(&network, &submission.token, &solved) {
        return Err(expired());
    }
    let batch: Batch = serde_json::from_str(&submission.batch).map_err(|_| invalid())?;
    let is_sized = (1..=MAX_TEXTS).contains(&batch.texts.len());
    if !is_sized || !is_language(&batch.language) {
        return Err(invalid());
    }
    check_texts(&edits.translations, &batch)?;
    let editor = edits.guard.editor(&network);
    let is_trusted = edits.has_key(headers);
    if !is_trusted {
        check_room(edits, &network, &editor)?;
    }
    let status = if is_trusted { Status::Taken } else { Status::Waiting };
    let line = |(key, text): (String, String)| {
        let (project, language) = (batch.project.clone(), batch.language.clone());
        let place = Place { project, language, key };
        Line { added: now(), editor: editor.clone(), place, text, status }
    };
    let mut lines: Vec<Line> = batch.texts.into_iter().map(line).collect();
    let log = saved(edits.translations.log())?;
    let is_known = |line: &Line| {
        let known = log.lines.get(&line.place).into_iter().flatten();
        let mut known = known.filter(|known| known.text == line.text);
        known.any(|known| [Status::Waiting, Status::Taken].contains(&known.status))
    };
    lines.retain(|line| is_trusted || !is_known(line));
    saved(edits.translations.append(&lines))?;
    Ok(answer(StatusCode::OK, json!({ "waiting": !is_trusted })))
}

fn check_texts(translations: &Translations, batch: &Batch) -> Result<(), Response> {
    let projects = locked(&translations.projects);
    let project = projects.get(&batch.project).ok_or_else(unknown_project)?;
    let flaws = batch.texts.iter().filter_map(|(key, text)| {
        let message = project.flaw(key, text)?;
        Some(json!({ "key": key, "message": message }))
    });
    let flaws: Vec<Value> = flaws.collect();
    if flaws.is_empty() {
        return Ok(());
    }
    Err(answer(StatusCode::UNPROCESSABLE_ENTITY, json!({ "errors": flaws })))
}

fn check_room(edits: &Edits, network: &str, editor: &str) -> Result<(), Response> {
    let log = saved(edits.translations.log())?;
    let own = log.all(Status::Waiting).filter(|line| line.editor == editor).count();
    let has_room = log.all(Status::Waiting).count() < MAX_WAITING
        && own < MAX_WAITING_PER_EDITOR
        && edits.guard.may_suggest(network);
    let reason = "Thank you, that is enough for today. Please come back tomorrow.";
    has_room.then_some(()).ok_or_else(|| refused(StatusCode::TOO_MANY_REQUESTS, reason))
}

async fn queue(State(edits): Site, headers: HeaderMap) -> Response {
    either(waiting(&edits, &headers))
}

fn waiting(edits: &Edits, headers: &HeaderMap) -> Outcome {
    edits.check_key(headers)?;
    let log = saved(edits.translations.log())?;
    let projects = locked(&edits.translations.projects);
    let lines = log.all(Status::Waiting).map(|line| {
        let Place { project, language, key } = &line.place;
        let project = projects.get(project);
        let source = project.and_then(|project| project.source(key));
        let current = log.taken(&line.place).map(|taken| &taken.text);
        let stored = || project?.languages.get(language)?.get(key);
        json!({
            "place": line.place,
            "text": line.text,
            "editor": line.editor,
            "added": line.added,
            "source": source.map(|source| &source.text),
            "now": current.or_else(stored),
        })
    });
    let lines: Vec<Value> = lines.collect();
    Ok(answer(StatusCode::OK, json!({ "waiting": lines })))
}

async fn decide(State(edits): Site, headers: HeaderMap, body: Bytes) -> Response {
    either(decided(&edits, &headers, &body))
}

fn decided(edits: &Edits, headers: &HeaderMap, body: &[u8]) -> Outcome {
    check_origin(headers)?;
    edits.check_key(headers)?;
    let decisions: Vec<Decision> = serde_json::from_slice(body).map_err(|_| invalid())?;
    let log = saved(edits.translations.log())?;
    let projects = locked(&edits.translations.projects);
    let mut lines = Vec::new();
    let mut errors = Vec::new();
    for Decision { place, text, changed, take } in decisions {
        let known = log.lines.get(&place).into_iter().flatten();
        let mut open = known.filter(|line| line.status == Status::Waiting);
        let Some(line) = open.find(|line| line.text == text) else { continue };
        let decided =
            |text: String, status| Line { added: now(), text, status, ..line.clone() };
        let wanted = changed.unwrap_or_else(|| text.clone());
        let flaw = projects.get(&place.project).map(|it| it.flaw(&place.key, &wanted));
        match flaw.unwrap_or_else(|| Some("the project is loading".into())) {
            Some(flaw) if take => {
                errors.push(json!({ "place": place, "text": text, "message": flaw }));
            }
            _ => {
                if !take || wanted != text {
                    lines.push(decided(text, Status::Dropped));
                }
                if take {
                    lines.push(decided(wanted, Status::Taken));
                }
            }
        }
    }
    saved(edits.translations.append(&lines))?;
    Ok(answer(StatusCode::OK, json!({ "errors": errors })))
}

#[cfg(test)]
impl Translations {
    pub fn load(&self, name: &str, project: Value) {
        self.replace(name, serde_json::from_value(project).unwrap()).unwrap();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> Project {
        let texts = json!([
            { "key": "greeting", "text": "Hello %1$s, read %2$d pages" },
            { "key": "books#one", "text": "%d book" },
            { "key": "books#other", "text": "%d books" },
            { "key": "store/title", "text": "Reader", "limit": 10 },
        ]);
        serde_json::from_value(json!({ "texts": texts, "languages": {} })).unwrap()
    }

    #[test]
    fn texts_keep_placeholders_and_limits() {
        let project = project();
        for (key, text) in [
            ("greeting", "%2$d Seiten, hallo %1$s"),
            ("books#few", "%d knihy"),
            ("books#one", "ein Buch"),
            ("store/title", "Leser"),
        ] {
            assert_eq!(project.flaw(key, text), None, "{key} {text}");
        }
        for (key, text) in [
            ("greeting", "Hallo %1$s"),
            ("greeting", "Hallo %1$s, %2$s Seiten"),
            ("greeting", "%1$s %2$d www.example.com"),
            ("greeting", "%1$s\n%2$d"),
            ("books#many", "viele"),
            ("books#several", "%d"),
            ("store/title", "Ein langer Titel"),
            ("store/title", "<b>x</b>"),
            ("store/title", " "),
            ("gone", "weg"),
        ] {
            assert!(project.flaw(key, text).is_some(), "{key} {text}");
        }
    }

    #[test]
    fn languages_have_short_codes() {
        assert!(["de", "fil", "pt-BR"].into_iter().all(is_language));
        let others = ["en", "", "DE", "de-", "de-de", "de/x", "german"];
        assert!(!others.into_iter().any(is_language));
    }
}
