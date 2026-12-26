// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

mod guard;
mod page;
mod rules;
mod store;
#[cfg(test)]
mod tests;
mod translations;

use crate::{covers, purge, views::ADDED};
use axum::{
    Json, Router,
    body::Bytes,
    extract::{DefaultBodyLimit, Path as Part, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use guard::Guard;
pub use guard::hex;
use page::{Page, Reader};
pub use page::{Source, normalized};
pub use rules::{AUTHOR, EDITION, Edit, MERGED, NEW, NO_IMAGE, SERIES, WORK};
use rules::{Check, MAX_EDITS, NEEDED, OTHER, is_image, isbn13};
pub use rules::{ROLES, fields, guide, is_single, is_written};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    env, fs, io,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    sync::{
        Arc, RwLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use store::{Entry, Record, Store, random_hex};
pub use store::{Overlay, migrate};
use tokio::{
    sync::{Mutex, Notify, Semaphore},
    task::spawn_blocking,
    time::{MissedTickBehavior, interval},
};
use translations::Translations;

const SITE: &str = "https://shlf.bid";
const KEY: &str = "edits.key";
const CLOSED: &str = "edits.closed";
const EXPORTED: &str = "edits.jsonl";
const MANIFEST: &str = "manifest.json";
const EXPORT_FORMAT: u32 = 1;
const GRACE: Duration = Duration::from_secs(7 * 86_400);
const READERS: usize = 4;
const MAX_READ: usize = 3;
const MAX_BODY: usize = 60 << 10;
const MAX_NOTE: usize = 500;
const MAX_WAITING: usize = 5000;
const MAX_WAITING_PER_EDITOR: usize = 250;
const RECENT: usize = 50;
const MAX_IMAGE: usize = 8 << 20;
const KEPT_UPLOADS: Duration = Duration::from_secs(60 * 86_400);
const MAX_UPLOADS: usize = 10_000;
const FOREVER: &str = "public, max-age=31536000, immutable";
const TOR_EXITS: &str = "https://onionoo.torproject.org/summary?flag=Exit&running=true";
const TOR_REFRESH: Duration = Duration::from_secs(1800);
const TOR_RETRY: Duration = Duration::from_secs(60);
const EXPORT_INTERVAL: Duration = Duration::from_secs(300);
const FOLLOW_INTERVAL: Duration = Duration::from_secs(5);
const PURGE_DELAY: Duration = Duration::from_secs(5);
const UNNUMBERED: u32 = 1000;
const VALUE_FLAWS: [&str; 2] = [
    "the old value is not on the page any more",
    "there is a value already, change that one",
];
const SCHEMA: &str = include_str!("edits/edit.schema.json");

pub fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.unwrap_or_default().as_secs()
}

pub struct Target {
    pub kind: &'static str,
    pub id: u32,
    pub names: Vec<String>,
    pub authors: Vec<String>,
    pub languages: Vec<String>,
}

pub trait Catalogue: Send + Sync {
    fn target(&self, kind: &str, id: u32) -> Option<Target>;
    fn name(&self, target: &Target, language: &str) -> String;
    fn image(&self, target: &Target, language: &str) -> Option<String>;
    fn values(&self, target: &Target, language: &str, isbn: &str) -> Vec<Edit>;
    fn editions(&self, target: &Target, language: &str) -> Vec<Value>;
    fn series(&self, id: u32, language: &str) -> Option<Value>;
    fn book_with_isbn(&self, isbn: &str) -> Option<u32>;
    fn has_book(&self, title: &str, authors: &[&str]) -> bool;
    fn shows_unedited(&self, edit: &Edit) -> bool;
}

pub struct Settings {
    pub directory: PathBuf,
    pub export: Option<PathBuf>,
}

impl Settings {
    pub fn from_env() -> Settings {
        let directory = env::var("EDITS_DIR").unwrap_or_else(|_| "edits".into());
        let export = env::var("EDITS_EXPORT").ok().map(PathBuf::from);
        Settings { directory: directory.into(), export }
    }
}

pub struct Edits {
    directory: PathBuf,
    export: Option<PathBuf>,
    guard: Guard,
    reader: Reader,
    places: Semaphore,
    store: Mutex<Store>,
    overlay: RwLock<Arc<Overlay>>,
    catalogue: RwLock<Option<Arc<dyn Catalogue>>>,
    is_exported: AtomicBool,
    translations: Translations,
    pub changed: Notify,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Submission {
    token: String,
    counter: u64,
    batch: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Batch {
    edits: Vec<Edit>,
    #[serde(default)]
    note: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "lowercase")]
enum Decision {
    Take(Vec<Taken>),
    Drop(Vec<Choice>),
    Undo(String),
    Revert(Vec<Choice>),
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    batch: String,
    index: usize,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Taken {
    batch: String,
    index: usize,
    edit: Edit,
}

#[derive(Deserialize)]
struct Solution {
    token: String,
    counter: u64,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Wanted {
    kind: String,
    id: u32,
    language: String,
    without_editions: bool,
}

type Outcome = Result<Response, Response>;
type Site = State<Arc<Edits>>;

pub fn router(edits: Arc<Edits>) -> Router {
    let images = Router::new()
        .route("/edits/image", post(upload))
        .layer(DefaultBodyLimit::max(MAX_IMAGE));
    Router::new()
        .route("/edits", post(submit))
        .route("/edits/page", get(current))
        .route("/edits/history", get(history))
        .route("/edits/challenge", get(challenge))
        .route("/edits/status/{batch}", get(batch_status))
        .route("/edits/queue", get(queue).post(decide))
        .merge(translations::router())
        .layer(DefaultBodyLimit::max(MAX_BODY))
        .merge(images)
        .route("/edits/image/{name}", get(uploaded))
        .route("/i/{name}/{file}", get(image))
        .route("/edit.schema.json", get(schema))
        .with_state(edits)
}

pub fn tag(kind: &str, id: u32) -> String {
    let letter = match kind {
        AUTHOR => "a",
        SERIES => "s",
        NEW => return tag(WORK, ADDED + id),
        _ => "w",
    };
    format!("{letter}{id}")
}

pub fn undo(directory: &Path, name: &str) -> io::Result<usize> {
    let record = Record::Undo { added: now(), name: name.into(), places: None };
    Store::open(directory)?.append(vec![record])
}

impl Edits {
    pub fn open(settings: Settings) -> io::Result<Arc<Edits>> {
        let store = Store::open(&settings.directory)?;
        let overlay = Arc::new(store.overlay());
        let translations = Translations::open(&settings.directory);
        Ok(Arc::new(Edits {
            directory: settings.directory,
            export: settings.export,
            guard: Guard::new(),
            reader: Reader::new(),
            places: Semaphore::new(READERS),
            store: Mutex::new(store),
            overlay: RwLock::new(overlay),
            catalogue: RwLock::default(),
            is_exported: AtomicBool::new(false),
            translations,
            changed: Notify::new(),
        }))
    }

    pub fn start(self: &Arc<Edits>) {
        tokio::spawn(keep_exits(self.clone()));
        tokio::spawn(keep_exporting(self.clone()));
        tokio::spawn(keep_following(self.clone()));
        tokio::spawn(translations::keep_projects(self.clone()));
    }

    pub async fn edited_image(&self, image: &str, file: &str) -> Response {
        covers::edited(&self.directory, image, file).await
    }

    pub fn overlay(&self) -> Arc<Overlay> {
        self.overlay.read().unwrap_or_else(|error| error.into_inner()).clone()
    }

    pub async fn set_catalogue(
        &self,
        catalogue: Arc<dyn Catalogue>,
    ) -> io::Result<usize> {
        let written = self.catalogue.write();
        *written.unwrap_or_else(|error| error.into_inner()) = Some(catalogue.clone());
        let mut store = self.store.lock().await;
        let mut duplicates: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let active = store.active().filter(|entry| entry.edit.field != OTHER);
        for entry in active.filter(|entry| catalogue.shows_unedited(&entry.edit)) {
            duplicates.entry(entry.batch.clone()).or_default().push(entry.index);
        }
        let records = duplicates.into_iter().map(|(batch, places)| Record::Compact {
            added: now(),
            batch,
            places,
        });
        let records: Vec<Record> = records.collect();
        if records.is_empty() {
            return Ok(0);
        }
        let count = store.append(records)?;
        self.refresh(&store);
        Ok(count)
    }

    fn refresh(&self, store: &Store) {
        let overlay = Arc::new(store.overlay());
        *self.overlay.write().unwrap_or_else(|error| error.into_inner()) = overlay;
        self.is_exported.store(false, Ordering::Relaxed);
        self.changed.notify_one();
    }

    fn view(&self) -> Result<View, Response> {
        let catalogue = self.catalogue.read().unwrap_or_else(|error| error.into_inner());
        let reason = "The catalogue is loading, try again in a minute.";
        let refusal = || refused(StatusCode::SERVICE_UNAVAILABLE, reason);
        let catalogue = catalogue.clone().ok_or_else(refusal)?;
        Ok(View { catalogue, overlay: self.overlay() })
    }

    fn uploads(&self) -> PathBuf {
        self.directory.join("images/waiting")
    }

    fn has_key(&self, headers: &HeaderMap) -> bool {
        let wanted = fs::read_to_string(self.directory.join(KEY)).unwrap_or_default();
        let given = headers.get(header::AUTHORIZATION).and_then(|key| key.to_str().ok());
        let given = given.and_then(|key| key.strip_prefix("Bearer ")).unwrap_or_default();
        !given.is_empty() && guard::hex(&Sha256::digest(given)) == wanted.trim()
    }

    fn check_key(&self, headers: &HeaderMap) -> Result<(), Response> {
        let refusal =
            || refused(StatusCode::FORBIDDEN, "This needs the key of the editor.");
        self.has_key(headers).then_some(()).ok_or_else(refusal)
    }

    fn network(&self, headers: &HeaderMap) -> Result<String, Response> {
        let is_closed = self.directory.join(CLOSED).exists();
        if is_closed && !self.has_key(headers) {
            return Err(refused(StatusCode::FORBIDDEN, "Editing is closed for now."));
        }
        let given = |name: &str| headers.get(name).and_then(|value| value.to_str().ok());
        let address = given("x-visitor-address").unwrap_or_default();
        let country = given("cf-ipcountry").unwrap_or_default();
        let reason = "Editing is not available from this network or over Tor.";
        let network = self.guard.network(address, country);
        network.ok_or_else(|| refused(StatusCode::FORBIDDEN, reason))
    }

    fn has_image(&self, name: &str) -> bool {
        let accepted = ["160", "192"].map(|width| format!("images/{name}.{width}.avif"));
        self.uploads().join(format!("{name}.jpg")).exists()
            || accepted.iter().any(|file| self.directory.join(file).exists())
    }

    async fn accept_images(&self, edits: &[Edit]) -> Result<(), Response> {
        let images =
            edits.iter().filter(|edit| ["cover", "photo"].contains(&&*edit.field));
        for edit in images.filter(|edit| !["", NO_IMAGE].contains(&&*edit.value)) {
            let waiting = self.uploads().join(format!("{}.jpg", edit.value));
            let Ok(jpeg) = fs::read(waiting) else { continue };
            let file = self.directory.join("images").join(&edit.value);
            saved(covers::write_sizes(jpeg, edit.field == "photo", file).await)?;
        }
        Ok(())
    }

    async fn published(
        &self,
        store: &mut Store,
        view: &View,
        batch: &str,
        editor: &str,
        mut edits: Vec<Edit>,
    ) -> Result<BTreeSet<String>, Response> {
        self.accept_images(&edits).await?;
        let first = store.next_new();
        let mut links = BTreeSet::new();
        let mut tags = Vec::new();
        for edit in &mut edits {
            match view.target(&edit.kind, edit.id) {
                Some(target) => {
                    links.extend(target.links());
                    tags.push(tag(target.kind, target.id));
                }
                None => {
                    edit.id += first;
                    links.insert(format!("/new/{}", edit.id));
                    tags.push(tag(NEW, edit.id));
                }
            }
            if edit.field == MERGED {
                tags.extend(edit.value.parse().map(|id| tag(&edit.kind, id)));
            }
        }
        let (batch, editor) = (batch.into(), editor.into());
        let record = Record::Publish { added: now(), batch, editor, edits };
        saved(store.append(vec![record]))?;
        self.refresh(store);
        tokio::spawn(purge_later(tags));
        Ok(links)
    }
}

async fn purge_later(tags: Vec<String>) {
    tokio::time::sleep(PURGE_DELAY).await;
    purge::tags(&tags).await;
}

async fn keep_exits(edits: Arc<Edits>) {
    let mut refresh = interval(TOR_REFRESH);
    refresh.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        refresh.tick().await;
        delete_old_uploads(&edits.uploads());
        match edits.reader.exits(TOR_EXITS).await {
            Some(exits) => edits.guard.know_exits(&exits),
            None => refresh.reset_after(TOR_RETRY),
        }
    }
}

async fn keep_following(edits: Arc<Edits>) {
    let mut tick = interval(FOLLOW_INTERVAL);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        let mut store = edits.store.lock().await;
        let before = store.position();
        if let Err(error) = store.catch_up() {
            eprintln!("cannot follow the edits log: {error}");
        }
        if store.position() != before {
            edits.refresh(&store);
        }
    }
}

async fn keep_exporting(edits: Arc<Edits>) {
    let Some(directory) = edits.export.clone() else { return };
    let mut tick = interval(EXPORT_INTERVAL);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        tick.tick().await;
        if edits.is_exported.swap(true, Ordering::Relaxed) {
            continue;
        }
        let lines = edits.store.lock().await.export();
        let written = spawn_blocking({
            let directory = directory.clone();
            move || write_export(&directory, &lines)
        });
        if let Ok(Err(error)) = written.await {
            eprintln!("cannot export edits: {error}");
            edits.is_exported.store(false, Ordering::Relaxed);
        }
    }
}

fn write_export(directory: &Path, lines: &str) -> io::Result<()> {
    let temporary = directory.join(".edits.tmp");
    let _ = fs::remove_dir_all(&temporary);
    fs::create_dir_all(&temporary)?;
    fs::write(temporary.join(EXPORTED), lines)?;
    let created = now();
    let manifest = json!({
        "format": EXPORT_FORMAT,
        "release": format!("edits-{}", date(created)),
        "created": created,
        "counts": { "edits": lines.lines().count() },
        "files": [{
            "name": EXPORTED,
            "size": lines.len(),
            "sha256": guard::hex(&Sha256::digest(lines)),
        }],
    });
    let manifest = serde_json::to_vec_pretty(&manifest).map_err(io::Error::other)?;
    fs::write(temporary.join(MANIFEST), manifest)?;
    for file in [EXPORTED, MANIFEST] {
        fs::set_permissions(temporary.join(file), fs::Permissions::from_mode(0o644))?;
    }
    fs::set_permissions(&temporary, fs::Permissions::from_mode(0o755))?;
    publish_dump(directory, &temporary)
}

fn publish_dump(directory: &Path, temporary: &Path) -> io::Result<()> {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let folder = format!(".dump-{}", stamp.as_nanos());
    fs::rename(temporary, directory.join(&folder))?;
    let current = directory.join("current");
    let previous = fs::read_link(&current).ok();
    let link = directory.join(".current.tmp");
    let _ = fs::remove_file(&link);
    std::os::unix::fs::symlink(&folder, &link)?;
    fs::rename(&link, &current)?;
    for entry in fs::read_dir(directory)?.flatten() {
        let name = entry.file_name();
        let is_kept =
            name == folder.as_str() || previous.as_deref() == Some(name.as_ref());
        if name.to_string_lossy().starts_with(".dump-") && !is_kept {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
    Ok(())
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

fn delete_old_uploads(directory: &Path) {
    for file in fs::read_dir(directory).into_iter().flatten().flatten() {
        let modified = file.metadata().and_then(|file| file.modified()).ok();
        let age = modified.and_then(|modified| modified.elapsed().ok());
        if age.is_some_and(|age| age > KEPT_UPLOADS) {
            let _ = fs::remove_file(file.path());
        }
    }
}

struct View {
    catalogue: Arc<dyn Catalogue>,
    overlay: Arc<Overlay>,
}

impl View {
    fn target(&self, kind: &str, id: u32) -> Option<Target> {
        match kind {
            EDITION => self.catalogue.target(WORK, id),
            NEW => self.new_book(id),
            _ => self.catalogue.target(kind, id),
        }
    }

    fn new_book(&self, id: u32) -> Option<Target> {
        let values = |field: &str| {
            let edits = self.overlay.about(NEW, id).filter(|edit| edit.field == field);
            edits.map(|edit| edit.value.clone()).collect::<Vec<_>>()
        };
        self.overlay.about(NEW, id).next()?;
        Some(Target {
            kind: NEW,
            id,
            names: values("title"),
            authors: values("author"),
            languages: values("language"),
        })
    }

    fn name(&self, target: &Target, language: &str) -> String {
        match target.kind {
            NEW => target.names.first().cloned().unwrap_or_default(),
            _ => self.catalogue.name(target, language),
        }
    }

    fn image(&self, target: &Target, language: &str) -> Option<String> {
        if target.kind != NEW {
            return self.catalogue.image(target, language);
        }
        let cover = self.overlay.text(NEW, target.id, "cover", "")?;
        Some(format!("/i/{cover}/160.avif"))
    }

    fn values(&self, target: &Target, language: &str, isbn: &str) -> Vec<Edit> {
        match target.kind {
            NEW => self.overlay.about(NEW, target.id).cloned().collect(),
            _ => self.catalogue.values(target, language, isbn),
        }
    }

    fn described(&self, edit: &Edit) -> Option<Value> {
        let target = self.target(&edit.kind, edit.id)?;
        Some(json!({
            "name": self.name(&target, &edit.language),
            "link": target.link(&edit.language),
            "image": self.image(&target, &edit.language),
            "by": target.authors.first(),
        }))
    }
}

impl Target {
    fn link(&self, language: &str) -> String {
        if self.kind == NEW {
            return format!("/new/{}", self.id);
        }
        let letter = match self.kind {
            AUTHOR => "author",
            SERIES => "series",
            _ => "book",
        };
        let is_known = self.languages.iter().any(|known| known == language);
        let first = self.languages.first().map_or("en", String::as_str);
        let language = if is_known { language } else { first };
        format!("/{letter}/{}/{language}", self.id)
    }

    fn links(&self) -> Vec<String> {
        self.languages.iter().map(|language| self.link(language)).collect()
    }
}

fn answer(status: StatusCode, body: Value) -> Response {
    (status, [(header::CACHE_CONTROL, "no-store")], Json(body)).into_response()
}

fn refused(status: StatusCode, reason: &str) -> Response {
    answer(status, json!({ "errors": [{ "message": reason }] }))
}

fn invalid() -> Response {
    refused(StatusCode::BAD_REQUEST, "This is not a batch in the known format.")
}

fn expired() -> Response {
    refused(
        StatusCode::FORBIDDEN,
        "The check of your browser has expired, please send again.",
    )
}

fn saved<T>(written: io::Result<T>) -> Result<T, Response> {
    written.map_err(|error| {
        eprintln!("cannot write edits: {error}");
        let reason = "This could not be saved, please try again later.";
        refused(StatusCode::INTERNAL_SERVER_ERROR, reason)
    })
}

fn check_origin(headers: &HeaderMap) -> Result<(), Response> {
    let given = |name| headers.get(name).and_then(|value| value.to_str().ok());
    let is_own = given(header::ORIGIN) == Some(SITE)
        && given(header::CONTENT_TYPE) == Some("application/json");
    let reason = "Edits are only taken from the editor on shlf.bid.";
    is_own.then_some(()).ok_or_else(|| refused(StatusCode::FORBIDDEN, reason))
}

fn either(outcome: Outcome) -> Response {
    outcome.unwrap_or_else(|response| response)
}

async fn schema() -> Response {
    let headers = [
        (header::CONTENT_TYPE, "application/schema+json"),
        (header::CACHE_CONTROL, "public, max-age=3600"),
    ];
    (headers, SCHEMA).into_response()
}

async fn challenge(State(edits): Site, headers: HeaderMap) -> Response {
    match edits.network(&headers) {
        Ok(network) => {
            let (token, bits) = edits.guard.challenge(&network);
            answer(StatusCode::OK, json!({ "token": token, "bits": bits }))
        }
        Err(refusal) => refusal,
    }
}

async fn upload(
    State(edits): Site,
    Query(solution): Query<Solution>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    either(kept(&edits, &solution, &headers, body).await)
}

async fn kept(
    edits: &Edits,
    solution: &Solution,
    headers: &HeaderMap,
    body: Bytes,
) -> Outcome {
    let is_own = headers.get(header::ORIGIN).is_some_and(|origin| origin == SITE);
    let network = edits.network(headers)?;
    let hash = guard::hex(&Sha256::digest(&body));
    let solved = guard::solution(&solution.token, &hash, solution.counter);
    if !is_own || !edits.guard.redeem(&network, &solution.token, &solved) {
        return Err(expired());
    }
    kept_image(edits, &network, headers, body).await
}

async fn kept_image(
    edits: &Edits,
    network: &str,
    headers: &HeaderMap,
    body: Bytes,
) -> Outcome {
    let directory = edits.uploads();
    let count = fs::read_dir(&directory).into_iter().flatten().count();
    let may_upload = count < MAX_UPLOADS && edits.guard.may_upload(network);
    if !edits.has_key(headers) && !may_upload {
        let reason = "Enough images were sent today, please come back tomorrow.";
        return Err(refused(StatusCode::TOO_MANY_REQUESTS, reason));
    }
    let Ok(_place) = edits.places.try_acquire() else {
        let reason = "Many people are editing right now, try again in a minute.";
        return Err(refused(StatusCode::SERVICE_UNAVAILABLE, reason));
    };
    let Some(jpeg) = covers::cleaned(body).await else {
        let reason = "This is not a usable JPEG, PNG, WebP or GIF image.";
        return Err(refused(StatusCode::UNPROCESSABLE_ENTITY, reason));
    };
    let name = guard::hex(&Sha256::digest(&jpeg)[..16]);
    let written = fs::create_dir_all(&directory)
        .and_then(|()| fs::write(directory.join(format!("{name}.jpg")), jpeg));
    saved(written)?;
    Ok(answer(StatusCode::OK, json!({ "image": name })))
}

async fn uploaded(
    State(edits): Site,
    Part(name): Part<String>,
    headers: HeaderMap,
) -> Response {
    if let Err(refusal) = edits.check_key(&headers) {
        return refusal;
    }
    let file = edits.uploads().join(format!("{name}.jpg"));
    let Some(jpeg) = is_image(&name).then(|| fs::read(file).ok()).flatten() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let headers =
        [(header::CONTENT_TYPE, "image/jpeg"), (header::CACHE_CONTROL, "no-store")];
    (headers, jpeg).into_response()
}

async fn image(
    State(edits): Site,
    Part((name, file)): Part<(String, String)>,
) -> Response {
    let width = file.strip_suffix(".avif").and_then(|width| width.parse::<u32>().ok());
    let Some(width) = width.filter(|_| is_image(&name)) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let file = edits.directory.join(format!("images/{name}.{width}.avif"));
    let Ok(image) = tokio::fs::read(file).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let headers =
        [(header::CONTENT_TYPE, "image/avif"), (header::CACHE_CONTROL, FOREVER)];
    (headers, image).into_response()
}

async fn current(State(edits): Site, Query(wanted): Query<Wanted>) -> Response {
    either(page_values(&edits, wanted))
}

fn page_values(edits: &Edits, wanted: Wanted) -> Outcome {
    let view = edits.view()?;
    if wanted.kind == SERIES {
        let series = view.catalogue.series(wanted.id, &wanted.language);
        let missing = || refused(StatusCode::NOT_FOUND, "There is no such series.");
        return Ok(answer(StatusCode::OK, series.ok_or_else(missing)?));
    }
    let Some(target) = view.target(&wanted.kind, wanted.id) else {
        return Err(refused(StatusCode::NOT_FOUND, "There is no such page."));
    };
    let language = match target.languages.contains(&wanted.language) {
        true => wanted.language,
        false => target.languages.first().cloned().unwrap_or_default(),
    };
    let editions = match target.kind {
        WORK if !wanted.without_editions => view.catalogue.editions(&target, &language),
        _ => Vec::new(),
    };
    let release = crate::data::current().map(|data| data.books.release.clone());
    let body = json!({
        "kind": target.kind,
        "id": target.id,
        "name": view.name(&target, &language),
        "language": language,
        "languages": target.languages,
        "link": target.link(&language),
        "image": view.image(&target, &language),
        "values": view.values(&target, &language, ""),
        "editions": editions,
        "catalogue_release": release,
    });
    Ok(answer(StatusCode::OK, body))
}

async fn history(
    State(edits): Site,
    Query(wanted): Query<Wanted>,
    headers: HeaderMap,
) -> Response {
    if let Err(refusal) = edits.check_key(&headers) {
        return refusal;
    }
    let kinds: &[&str] = match wanted.kind.as_str() {
        WORK => &[WORK, EDITION, SERIES],
        kind => &[kind],
    };
    let store = edits.store.lock().await;
    let entries = store.active().rev().filter(|Entry { edit, .. }| {
        edit.id == wanted.id && kinds.contains(&edit.kind.as_str())
    });
    let changes: Vec<Value> = entries.map(|entry| json!(entry)).collect();
    answer(StatusCode::OK, json!({ "changes": changes }))
}

async fn queue(State(edits): Site, headers: HeaderMap) -> Response {
    either(listed(&edits, &headers).await)
}

async fn listed(edits: &Edits, headers: &HeaderMap) -> Outcome {
    edits.check_key(headers)?;
    let view = edits.view()?;
    let store = edits.store.lock().await;
    let waiting = store.waiting.iter().map(|suggestion| {
        let about: Vec<_> =
            suggestion.edits.iter().map(|edit| view.described(edit)).collect();
        let mut shown = json!(suggestion);
        shown["about"] = json!(about);
        shown
    });
    let recent = store.active().rev().take(RECENT).map(|entry| {
        let mut shown = json!(entry);
        shown["about"] = json!(view.described(&entry.edit));
        shown
    });
    let (waiting, recent) = (waiting.collect::<Vec<_>>(), recent.collect::<Vec<_>>());
    Ok(answer(StatusCode::OK, json!({ "waiting": waiting, "recent": recent })))
}

async fn submit(State(edits): Site, headers: HeaderMap, body: Bytes) -> Response {
    either(accept(&edits, &headers, &body).await)
}

async fn accept(edits: &Edits, headers: &HeaderMap, body: &[u8]) -> Outcome {
    check_origin(headers)?;
    let network = edits.network(headers)?;
    let submission: Submission = serde_json::from_slice(body).map_err(|_| invalid())?;
    let solved =
        guard::solution(&submission.token, &submission.batch, submission.counter);
    if !edits.guard.redeem(&network, &submission.token, &solved) {
        return Err(expired());
    }
    let batch: Batch = serde_json::from_str(&submission.batch).map_err(|_| invalid())?;
    taken_batch(edits, &network, headers, batch, false).await
}

fn limits(edits: &Edits, network: &str) -> Value {
    let tomorrow = (now() / 86_400 + 1) * 86_400;
    json!({
        "batches_left_today": edits.guard.batches_left(network),
        "edits_per_batch": MAX_EDITS,
        "resets": format!("{}T00:00:00Z", date(tomorrow)),
    })
}

async fn taken_batch(
    edits: &Edits,
    network: &str,
    headers: &HeaderMap,
    mut batch: Batch,
    is_partial: bool,
) -> Outcome {
    let view = edits.view()?;
    let is_trusted = edits.has_key(headers);
    let editor = edits.guard.editor(network);
    let mut store = edits.store.lock().await;
    let refused_edits =
        check_batch(edits, &store, &view, &mut batch, is_trusted, is_partial)?;
    if is_trusted {
        let name = random_hex(6);
        let links =
            edits.published(&mut store, &view, &name, &editor, batch.edits).await?;
        return Ok(answer(StatusCode::OK, json!({ "batch": name, "links": links })));
    }
    if !edits.guard.may_suggest(network) {
        let reason = "Thank you, that is enough for today. Please come back tomorrow.";
        return Err(refused(StatusCode::TOO_MANY_REQUESTS, reason));
    }
    drop(store);
    let checks = checks(edits, &view, network, &batch.edits).await;
    let mut store = edits.store.lock().await;
    let own = store.waiting.iter().filter(|known| known.editor == editor).count();
    if store.waiting.len() >= MAX_WAITING || own >= MAX_WAITING_PER_EDITOR {
        let reason = "Many suggestions are waiting already, please come back later.";
        return Err(refused(StatusCode::TOO_MANY_REQUESTS, reason));
    }
    if store.waiting.iter().any(|known| known.edits == batch.edits) {
        let reason = "Someone has suggested exactly this already, thank you.";
        return Err(refused(StatusCode::CONFLICT, reason));
    }
    let name = random_hex(6);
    let sent = batch.edits.len() + refused_edits.len();
    let refused_at: Vec<u64> =
        refused_edits.iter().filter_map(|refusal| refusal["index"].as_u64()).collect();
    let kept: Vec<u64> =
        (0..sent as u64).filter(|index| !refused_at.contains(index)).collect();
    let record = Record::Suggest {
        added: now(),
        batch: name.clone(),
        editor,
        note: batch.note,
        edits: batch.edits,
        checks,
    };
    saved(store.append(vec![record]))?;
    let mut answered = json!({ "waiting": true, "batch": name });
    if is_partial {
        answered["kept"] = json!(kept);
        answered["refused"] = json!(refused_edits);
        answered["limits"] = limits(edits, network);
    }
    Ok(answer(StatusCode::OK, answered))
}

async fn batch_status(State(edits): Site, Part(name): Part<String>) -> Response {
    edits.status(&name).await
}

impl Edits {
    pub async fn status(&self, name: &str) -> Response {
        let store = self.store.lock().await;
        let waiting = store.waiting.iter().find(|suggestion| suggestion.batch == name);
        let waiting =
            waiting.map(|suggestion| suggestion.places.clone()).unwrap_or_default();
        let entries = store.entries.iter().filter(|entry| entry.batch == name);
        let (taken, undone): (Vec<&Entry>, Vec<&Entry>) =
            entries.partition(|entry| entry.active);
        let indices = |entries: Vec<&Entry>| -> Vec<usize> {
            entries.iter().map(|entry| entry.index).collect()
        };
        if waiting.is_empty() && taken.is_empty() && undone.is_empty() {
            let reason =
                "No edit of this batch waits or was taken: dropped or never sent.";
            return refused(StatusCode::NOT_FOUND, reason);
        }
        let status = json!({
            "batch": name,
            "waiting": waiting,
            "taken": indices(taken),
            "undone": indices(undone),
        });
        answer(StatusCode::OK, status)
    }

    pub fn page(&self, kind: &str, id: u32, language: &str, editions: bool) -> Response {
        let wanted = Wanted {
            kind: kind.into(),
            id,
            language: language.into(),
            without_editions: !editions,
        };
        either(page_values(self, wanted))
    }

    pub async fn suggest(
        &self,
        headers: &HeaderMap,
        edits: Value,
        note: String,
    ) -> Response {
        let batch = serde_json::from_value(json!({ "edits": edits, "note": note }));
        let batch: Batch = match batch {
            Ok(batch) => batch,
            Err(error) => return refused(StatusCode::BAD_REQUEST, &error.to_string()),
        };
        let network = match self.network(headers) {
            Ok(network) => network,
            Err(refusal) => return refusal,
        };
        either(taken_batch(self, &network, headers, batch, true).await)
    }

    pub async fn upload(&self, headers: &HeaderMap, image: Bytes) -> Response {
        let network = match self.network(headers) {
            Ok(network) => network,
            Err(refusal) => return refusal,
        };
        either(kept_image(self, &network, headers, image).await)
    }
}

async fn decide(State(edits): Site, headers: HeaderMap, body: Bytes) -> Response {
    either(decided(&edits, &headers, &body).await)
}

async fn decided(edits: &Edits, headers: &HeaderMap, body: &[u8]) -> Outcome {
    check_origin(headers)?;
    edits.check_key(headers)?;
    let decision: Decision = serde_json::from_slice(body).map_err(|_| invalid())?;
    let view = edits.view()?;
    let mut store = edits.store.lock().await;
    let (name, places) = match decision {
        Decision::Take(taken) => return take(edits, &mut store, &view, taken).await,
        Decision::Drop(dropped) => {
            let records = grouped(&dropped, |batch, places| Record::Decide {
                added: now(),
                batch,
                places: Some(places),
            });
            let count = saved(store.append(records))?;
            return Ok(answer(StatusCode::OK, json!({ "dropped": count })));
        }
        Decision::Undo(batch) => (Some(batch), Vec::new()),
        Decision::Revert(chosen) => (None, chosen),
    };
    let is_chosen = |entry: &Entry| match &name {
        Some(name) => entry.batch == *name,
        None => {
            places.iter().any(|it| (&it.batch, it.index) == (&entry.batch, entry.index))
        }
    };
    let tags = store.active().filter(|entry| is_chosen(entry)).flat_map(|entry| {
        let target = view.target(&entry.edit.kind, entry.edit.id);
        let own = tag(&entry.edit.kind, entry.edit.id);
        target.map(|target| tag(target.kind, target.id)).into_iter().chain([own])
    });
    let tags: Vec<String> = tags.collect();
    let records = match name {
        Some(name) => vec![Record::Undo { added: now(), name, places: None }],
        None => grouped(&places, |name, places| Record::Undo {
            added: now(),
            name,
            places: Some(places),
        }),
    };
    let count = saved(store.append(records))?;
    edits.refresh(&store);
    tokio::spawn(purge_later(tags));
    Ok(answer(StatusCode::OK, json!({ "undone": count })))
}

fn grouped(
    chosen: &[Choice],
    record: impl Fn(String, Vec<usize>) -> Record,
) -> Vec<Record> {
    let mut places: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for choice in chosen {
        places.entry(&choice.batch).or_default().push(choice.index);
    }
    places.into_iter().map(|(batch, places)| record(batch.into(), places)).collect()
}

fn refusal(batch: &str, index: usize, message: &str) -> Value {
    json!({ "batch": batch, "index": index, "message": message })
}

async fn take(
    edits: &Edits,
    store: &mut Store,
    view: &View,
    taken: Vec<Taken>,
) -> Outcome {
    let freed = freed_isbns(store, taken.iter().map(|one| one.edit.clone()));
    let mut batches: BTreeMap<String, Vec<Taken>> = BTreeMap::new();
    let mut errors = Vec::new();
    for one in taken {
        let suggestion = store.waiting.iter().find(|known| known.batch == one.batch);
        if suggestion.is_some_and(|known| known.places.contains(&one.index)) {
            batches.entry(one.batch.clone()).or_default().push(one);
        } else {
            errors.push(refusal(&one.batch, one.index, "this was decided already"));
        }
    }
    let mut count = 0;
    let mut links = BTreeSet::new();
    let decision = random_hex(6);
    for (name, taken) in batches {
        let places: Vec<usize> = taken.iter().map(|one| one.index).collect();
        let edits_taken = taken.into_iter().map(|one| one.edit).collect();
        let mut batch = Batch { edits: edits_taken, note: String::new() };
        let flaws = flaws(edits, view, &mut batch, &freed, true);
        let has_flaw = |at: usize| flaws.iter().any(|(index, _)| *index == at);
        let is_broken = |edit: &Edit| {
            let mut all = batch.edits.iter().enumerate();
            all.any(|(at, other)| {
                (edit.kind == NEW && edit.id < UNNUMBERED)
                    && (&*other.kind, other.id) == (NEW, edit.id)
                    && has_flaw(at)
            })
        };
        let flawed =
            flaws.iter().map(|(at, message)| refusal(&name, places[*at], message));
        errors.extend(flawed);
        let good = batch.edits.iter().zip(&places).enumerate();
        let good = good.filter(|(at, (edit, _))| !has_flaw(*at) && !is_broken(edit));
        let (good, chosen): (Vec<Edit>, Vec<usize>) =
            good.map(|(_, (edit, place))| (edit.clone(), *place)).unzip();
        if good.is_empty() {
            continue;
        }
        let sender = store.waiting.iter().find(|known| known.batch == name);
        let editor = sender.map_or(String::new(), |known| known.editor.clone());
        count += good.len();
        links.extend(edits.published(store, view, &decision, &editor, good).await?);
        let record = Record::Decide { added: now(), batch: name, places: Some(chosen) };
        saved(store.append(vec![record]))?;
    }
    let body =
        json!({ "taken": count, "batch": decision, "links": links, "errors": errors });
    Ok(answer(StatusCode::OK, body))
}

fn check_batch(
    edits: &Edits,
    store: &Store,
    view: &View,
    batch: &mut Batch,
    is_trusted: bool,
    is_partial: bool,
) -> Result<Vec<Value>, Response> {
    let is_small = (1..=MAX_EDITS).contains(&batch.edits.len());
    if !is_small || batch.note.chars().count() > MAX_NOTE {
        let reason = format!(
            "A batch has 1 to {MAX_EDITS} changes and a note of up to {MAX_NOTE} letters."
        );
        return Err(refused(StatusCode::BAD_REQUEST, &reason));
    }
    let waiting = store.waiting.iter().flat_map(|suggestion| suggestion.edits.clone());
    let freed = freed_isbns(store, waiting.chain(batch.edits.iter().cloned()));
    let found = flaws(edits, view, batch, &freed, is_trusted);
    let errors = found
        .iter()
        .map(|(index, message)| json!({ "index": index, "message": message }));
    let errors: Vec<Value> = errors.collect();
    let unprocessable = |errors: Vec<Value>| {
        answer(StatusCode::UNPROCESSABLE_ENTITY, json!({ "errors": errors }))
    };
    if errors.is_empty() {
        return Ok(errors);
    }
    let is_all = found.len() == batch.edits.len();
    if !is_partial || is_all {
        return Err(unprocessable(errors));
    }
    let mut index = 0;
    batch.edits.retain(|_| {
        index += 1;
        !found.iter().any(|(flawed, _)| *flawed == index - 1)
    });
    let rest = flaws(edits, view, batch, &freed, is_trusted);
    match rest.is_empty() {
        true => Ok(errors),
        false => Err(unprocessable(errors)),
    }
}

fn freed_isbns(store: &Store, edits: impl Iterator<Item = Edit>) -> HashSet<String> {
    let done = store.active().map(|entry| entry.edit.clone());
    let removals = done.chain(edits).filter(|edit| {
        (&*edit.kind, &*edit.field, &*edit.value) == (EDITION, "isbn", "")
    });
    removals.map(|edit| edit.edition).collect()
}

fn flaws(
    edits: &Edits,
    view: &View,
    batch: &mut Batch,
    freed: &HashSet<String>,
    is_trusted: bool,
) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    let new_flaws: Vec<_> =
        batch.edits.iter().map(|edit| new_book_flaw(view, &batch.edits, edit)).collect();
    for (index, (edit, new_flaw)) in batch.edits.iter_mut().zip(new_flaws).enumerate() {
        let target = view.target(&edit.kind, edit.id);
        let is_image = ["cover", "photo"].contains(&edit.field.as_str());
        let has_image = || {
            ["", NO_IMAGE].contains(&edit.value.as_str()) || edits.has_image(&edit.value)
        };
        let flaw = match &target {
            _ if edit.flaw().is_some() => edit.flaw(),
            _ if is_image && !has_image() => Some("please choose the image again"),
            None if edit.kind == NEW && edit.id < UNNUMBERED => new_flaw,
            None => Some("there is no such book or author"),
            _ if !is_trusted && edit.needs_source() && edit.source.is_empty() => {
                Some("please say where this can be read")
            }
            Some(target) => pointless(view, edit, target, freed),
        };
        let flaw = flaw.map(|flaw| match (&target, VALUE_FLAWS.contains(&flaw)) {
            (Some(target), true) => {
                format!("{flaw}: it is now {}", shown_now(view, edit, target))
            }
            _ => flaw.to_string(),
        });
        found.extend(flaw.map(|flaw| (index, flaw)));
        edit.id = target.map_or(edit.id, |target| target.id);
    }
    found
}

fn shown_now(view: &View, edit: &Edit, target: &Target) -> String {
    let isbn = if edit.kind == EDITION { edit.edition.as_str() } else { "" };
    let values = view.values(target, &edit.language, isbn);
    let values = values.iter().filter(|known| known.field == edit.field);
    let values: Vec<String> =
        values.map(|known| format!("\"{}\"", known.value)).collect();
    match values.is_empty() {
        true => "empty".into(),
        false => values.join(", "),
    }
}

fn new_book_flaw(view: &View, batch: &[Edit], edit: &Edit) -> Option<&'static str> {
    if edit.kind != NEW {
        return None;
    }
    if edit.field == "isbn" {
        let known =
            isbn13(&edit.value).and_then(|isbn| view.catalogue.book_with_isbn(&isbn));
        return known.map(|_| "a book with this ISBN is in the catalogue already");
    }
    let own = || batch.iter().filter(|other| other.kind == NEW && other.id == edit.id);
    let is_first = own().next().is_some_and(|first| std::ptr::eq(first, edit));
    if is_first && NEEDED.iter().any(|field| own().all(|other| other.field != *field)) {
        return Some("a new book needs a title, an author and a language");
    }
    if edit.field != "title" {
        return None;
    }
    let authors = own().filter(|other| other.field == "author");
    let authors: Vec<&str> = authors.map(|author| author.value.as_str()).collect();
    let is_known = view.catalogue.has_book(&edit.value, &authors);
    is_known.then_some("this book is in the catalogue already, please edit it there")
}

fn pointless(
    view: &View,
    edit: &Edit,
    target: &Target,
    freed: &HashSet<String>,
) -> Option<&'static str> {
    if edit.field == OTHER {
        return None;
    }
    if edit.field == MERGED && !edit.value.is_empty() {
        let into = edit.value.parse().ok().and_then(|id| view.target(target.kind, id));
        let is_other = into.as_ref().is_some_and(|into| into.id != target.id);
        let is_circle = into.is_some_and(|into| {
            view.overlay.merged(target.kind, into.id) == Some(target.id)
        });
        let is_wrong = !is_other || is_circle;
        return is_wrong.then_some("choose another book or author that stays");
    }
    if edit.kind == EDITION {
        return pointless_edition(view, edit, target, freed);
    }
    let same = |one: &str, other: &str| normalized(one) == normalized(other);
    let known = match edit.language.is_empty() {
        true => {
            let languages = target.languages.iter();
            languages.flat_map(|code| view.values(target, code, "")).collect()
        }
        false => view.values(target, &edit.language, ""),
    };
    let mut known = known.iter().filter(|known| known.field == edit.field);
    let has_old = known.clone().any(|known| same(&known.value, &edit.old));
    if !edit.old.is_empty() && !has_old {
        return Some("the old value is not on the page any more");
    }
    let is_filled = is_single(&edit.kind, &edit.field) && known.clone().next().is_some();
    if edit.old.is_empty() && is_filled {
        return Some("there is a value already, change that one");
    }
    let is_known = known.any(|known| {
        known.value == edit.value
            && (&known.detail, known.year) == (&edit.detail, edit.year)
    });
    is_known.then_some("this is on the page already")
}

fn pointless_edition(
    view: &View,
    edit: &Edit,
    target: &Target,
    freed: &HashSet<String>,
) -> Option<&'static str> {
    let known = view.values(target, "", &edit.edition);
    let elsewhere = view.catalogue.book_with_isbn(&edit.edition);
    let is_elsewhere = elsewhere.is_some_and(|book| book != target.id);
    if known.is_empty() && is_elsewhere && !freed.contains(&edit.edition) {
        return Some("another book has this ISBN, remove it there first");
    }
    if edit.field == "isbn" {
        let is_removal = edit.value.is_empty() && edit.old == edit.edition;
        let is_flaw = !is_removal || known.is_empty();
        return is_flaw
            .then_some("an ISBN can only be removed, add a new edition instead");
    }
    let now = known.iter().find(|known| known.field == edit.field);
    let now = now.map_or("", |known| &known.value);
    if normalized(now) != normalized(&edit.old) {
        return Some(match edit.old.is_empty() {
            true => "there is a value already, change that one",
            false => "the old value is not on the page any more",
        });
    }
    (now == edit.value).then_some("this is on the page already")
}

async fn checks(edits: &Edits, view: &View, network: &str, batch: &[Edit]) -> Vec<Check> {
    let judged = batch.iter().filter(|edit| edit.can_be_proven());
    let addresses: BTreeSet<&str> = judged.map(|edit| edit.source.as_str()).collect();
    let sources = addresses.into_iter();
    let sources = sources.filter_map(|address| Some((address, Source::parse(address)?)));
    let mut pages: HashMap<&str, Option<Page>> = HashMap::new();
    for (address, source) in sources.take(MAX_READ) {
        let Ok(_place) = edits.places.try_acquire() else { break };
        if !edits.guard.may_read(network, 1) {
            break;
        }
        pages.insert(address, edits.reader.read(&source).await);
    }
    let check = |edit: &Edit| {
        let page = pages.get(edit.source.as_str()).filter(|_| edit.can_be_proven());
        let target = view.target(&edit.kind, edit.id);
        let (Some(Some(page)), Some(target)) = (page, target) else { return Check::Open };
        match is_about(page, &target) && edit.is_proven(page) {
            true => Check::Proven,
            false => Check::Doubtful,
        }
    };
    batch.iter().map(check).collect()
}

fn is_about(page: &Page, target: &Target) -> bool {
    let is_titled = |names: &[String]| names.iter().any(|name| page.is_titled(name));
    let states = |names: &[String]| names.iter().any(|name| page.states(name));
    if target.authors.is_empty() {
        return is_titled(&target.names);
    }
    is_titled(&target.names) && states(&target.authors)
        || is_titled(&target.authors) && states(&target.names)
}
