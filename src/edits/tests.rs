// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use super::*;
use crate::{
    covers::tests::scratch,
    data::{Kind, Overlay as _},
};
use axum::body::{Body, to_bytes};
use axum::http::Request;
use base64::{Engine, engine::general_purpose::STANDARD};
use tower::ServiceExt;

const EDIT_KEY: &str = "a key only for this test";

struct Fake;

impl Catalogue for Fake {
    fn target(&self, kind: &str, id: u32) -> Option<Target> {
        let names = |names: &[&str]| names.iter().map(|name| name.to_string()).collect();
        match (kind, id) {
            (WORK, 12) => Some(Target {
                kind: WORK,
                id: 12,
                names: names(&["Harbour Lights"]),
                authors: names(&["Mira Tollander"]),
                languages: names(&["en"]),
            }),
            (AUTHOR, 100) => Some(Target {
                kind: AUTHOR,
                id: 100,
                names: names(&["Mira Tollander"]),
                authors: Vec::new(),
                languages: names(&["en"]),
            }),
            _ => None,
        }
    }

    fn name(&self, target: &Target, _: &str) -> String {
        target.names[0].clone()
    }

    fn image(&self, target: &Target, language: &str) -> Option<String> {
        Some(format!("/book/{}/{language}/160.avif", target.id))
    }

    fn values(&self, target: &Target, language: &str, _: &str) -> Vec<Edit> {
        let title = Edit {
            kind: WORK.into(),
            id: target.id,
            field: "title".into(),
            value: "Harbour Lights".into(),
            language: language.into(),
            ..Edit::default()
        };
        vec![title]
    }

    fn editions(&self, _: &Target, _: &str) -> Vec<Value> {
        Vec::new()
    }

    fn series(&self, _: u32, _: &str) -> Option<Value> {
        None
    }

    fn book_with_isbn(&self, _: &str) -> Option<u32> {
        None
    }

    fn has_book(&self, title: &str, _: &[&str]) -> bool {
        title == "Harbour Lights"
    }

    fn shows_unedited(&self, edit: &Edit) -> bool {
        edit.value == "Known Already"
    }
}

struct Test {
    edits: Arc<Edits>,
    directory: PathBuf,
}

impl Drop for Test {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

impl Test {
    async fn new() -> Test {
        let directory = scratch("edits");
        fs::create_dir_all(&directory).unwrap();
        fs::write(directory.join(KEY), guard::hex(&Sha256::digest(EDIT_KEY))).unwrap();
        let settings = Settings { directory: directory.clone(), export: None };
        let edits = Edits::open(settings).unwrap();
        edits.guard.know_exits(&["203.0.113.9".to_string()]);
        edits.set_catalogue(Arc::new(Fake)).await.unwrap();
        Test { edits, directory }
    }

    async fn send(&self, key: &str, address: &str, body: Option<String>) -> (u16, Value) {
        let request = Request::builder()
            .method(if body.is_some() { "POST" } else { "GET" })
            .uri(address)
            .header(header::AUTHORIZATION, format!("Bearer {key}"))
            .header(header::ORIGIN, SITE)
            .header(header::CONTENT_TYPE, "application/json")
            .header("x-visitor-address", "198.51.100.7")
            .header("cf-ipcountry", "DE");
        let request = request.body(Body::from(body.unwrap_or_default())).unwrap();
        let response = router(self.edits.clone()).oneshot(request).await.unwrap();
        let status = response.status().as_u16();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    async fn edit(&self, key: &str, edits: Value) -> (u16, Value) {
        self.solved(key, "/edits", json!({ "edits": edits, "note": "Hello" })).await
    }

    async fn solved(&self, key: &str, address: &str, batch: Value) -> (u16, Value) {
        let batch = batch.to_string();
        let (_, challenge) = self.send(key, "/edits/challenge", None).await;
        let token = challenge["token"].as_str().unwrap().to_string();
        let bits = challenge["bits"].as_u64().unwrap() as u32;
        let counter = Guard::solve(&token, &batch, bits);
        let body = json!({ "token": token, "counter": counter, "batch": batch });
        self.send(key, address, Some(body.to_string())).await
    }

    async fn decide(&self, decision: Value) -> (u16, Value) {
        self.send(EDIT_KEY, "/edits/queue", Some(decision.to_string())).await
    }

    async fn queue(&self) -> Value {
        self.send(EDIT_KEY, "/edits/queue", None).await.1
    }
}

fn change(field: &str, old: &str, value: &str) -> Value {
    let mut edit = json!({ "kind": "work", "id": 12, "field": field, "value": value,
        "source": "https://library.example.com/harbour" });
    if !old.is_empty() {
        edit["old"] = json!(old);
    }
    if ["title", "summary", "cover"].contains(&field) {
        edit["language"] = json!("en");
    }
    edit
}

#[tokio::test]
async fn only_the_key_opens_the_queue() {
    let test = Test::new().await;
    for key in ["", "wrong"] {
        let undo = Some(r#"{"undo":"x"}"#.to_string());
        assert_eq!(test.send(key, "/edits/queue", None).await.0, 403);
        assert_eq!(test.send(key, "/edits/queue", undo).await.0, 403);
        let image = format!("/edits/image/{}", "0".repeat(32));
        assert_eq!(test.send(key, &image, None).await.0, 403);
    }
    assert_eq!(test.send(EDIT_KEY, "/edits/queue", None).await.0, 200);
}

#[tokio::test]
async fn suggestions_wait_and_edits_with_the_key_do_not() {
    let test = Test::new().await;
    let summary = "Mira sails home and finds the harbour gone.";
    let suggested = json!([
        change("title", "Harbour Lights", "Harbor Lights"),
        change("summary", "", summary),
        change("main_character", "", "Emil Falk"),
    ]);
    let (status, answer) = test.edit("", suggested.clone()).await;
    assert_eq!((status, &answer["waiting"]), (200, &json!(true)), "{answer}");
    assert_eq!(test.edit("", suggested).await.0, 409, "suggested twice");
    assert!(test.edits.overlay().about(WORK, 12).next().is_none());

    let queue = test.queue().await;
    let waiting = &queue["waiting"][0];
    assert_eq!(waiting["note"], "Hello");
    assert_eq!(waiting["about"][0]["link"], "/book/12/en");
    let batch = &waiting["batch"];
    let take = json!({ "take": [taken(batch, 0), taken(batch, 1)] });
    let (_, answer) = test.decide(take.clone()).await;
    assert_eq!(
        (&answer["taken"], &answer["errors"]),
        (&json!(2), &json!([])),
        "{answer}"
    );
    let (_, answer) = test.decide(take).await;
    assert!(answer.to_string().contains("decided already"));
    let left = test.queue().await["waiting"][0].clone();
    assert_eq!(
        (&left["places"], &left["edits"][0]["value"]),
        (&json!([2]), &json!("Emil Falk"))
    );
    let drop = json!({ "drop": [{ "batch": waiting["batch"], "index": 2 }] });
    assert_eq!(test.decide(drop).await.1["dropped"], 1);
    assert_eq!(test.queue().await["waiting"], json!([]));
    let overlay = test.edits.overlay();
    assert_eq!(overlay.text(WORK, 12, "title", "en"), Some("Harbor Lights"));
    assert_eq!(overlay.edits(Kind::Work, 12).len(), 3, "two values and a removal");

    let (status, answer) = test.edit(EDIT_KEY, json!([change("tag", "", "Sea")])).await;
    assert_eq!(status, 200, "{answer}");
    assert!(test.edits.overlay().about(WORK, 12).any(|edit| edit.value == "Sea"));
    assert_eq!(test.decide(json!({ "undo": answer["batch"] })).await.1["undone"], 1);
    assert!(!test.edits.overlay().about(WORK, 12).any(|edit| edit.value == "Sea"));
}

fn taken(batch: &Value, index: usize) -> Value {
    json!({ "batch": batch, "index": index, "edit": suggested(index) })
}

fn suggested(index: usize) -> Value {
    let summary = "Mira sails home and finds the harbour gone.";
    [change("title", "Harbour Lights", "Harbor Lights"), change("summary", "", summary)]
        [index]
        .clone()
}

#[tokio::test]
async fn useless_suggestions_are_refused_with_a_reason() {
    let test = Test::new().await;
    let mut unsourced = change("main_character", "", "Emil Falk");
    unsourced["source"] = json!("");
    for (edit, reason) in [
        (change("title", "", "Harbour Two"), "a value already"),
        (change("title", "Harbor", "Harbour Two"), "not on the page"),
        (change("title", "Harbour Lights", "Harbour Lights"), "on the page already"),
        (change("title", "Harbour Lights", ""), "no value"),
        (change("summary", "", "Visit www.example.com for cheap watches"), "no links"),
        (change("cover", "", &"0".repeat(32)), "image again"),
        (unsourced, "where this can be read"),
    ] {
        let (status, answer) = test.edit("", json!([edit])).await;
        assert_eq!(status, 422, "{answer}");
        assert!(answer.to_string().contains(reason), "{reason}: {answer}");
    }
    assert_eq!(test.queue().await["waiting"], json!([]));
}

#[tokio::test]
async fn the_log_is_read_again_and_duplicates_of_the_catalogue_leave() {
    let test = Test::new().await;
    let edits =
        json!([change("tag", "", "Known Already"), change("tag", "", "Lighthouses")]);
    assert_eq!(test.edit(EDIT_KEY, edits).await.0, 200);
    let tags = |overlay: &Overlay| overlay.about(WORK, 12).count();
    assert_eq!(tags(&test.edits.overlay()), 2);

    assert_eq!(test.edits.set_catalogue(Arc::new(Fake)).await.unwrap(), 1);
    assert_eq!(tags(&test.edits.overlay()), 1);
    let store = Store::open(&test.directory).unwrap();
    assert_eq!(tags(&store.overlay()), 1, "compaction is in the log");
    assert_eq!(store.entries.len(), 2, "the history keeps both");
    let exported = store.export();
    assert!(exported.contains("Lighthouses") && !exported.contains("Known Already"));
    assert!(!exported.contains("editor"));
}

#[tokio::test]
async fn new_books_get_numbers_and_merges_lead_to_the_one_that_stays() {
    let test = Test::new().await;
    let book = json!([
        new("title", "The Lantern Keeper"),
        new("author", "Olaf Dahl"),
        new("language", "en")
    ]);
    let (status, answer) = test.edit(EDIT_KEY, book).await;
    assert_eq!(status, 200, "{answer}");
    assert_eq!(answer["links"], json!(["/new/1001"]));
    let overlay = test.edits.overlay();
    assert_eq!(overlay.new_books(), [1001]);

    let known = json!([
        new("title", "Harbour Lights"),
        new("author", "Mira Tollander"),
        new("language", "en")
    ]);
    let (status, answer) = test.edit(EDIT_KEY, known).await;
    assert!(status == 422 && answer.to_string().contains("in the catalogue already"));
}

fn new(field: &str, value: &str) -> Value {
    json!({ "kind": "new", "id": 1, "field": field, "value": value })
}

#[test]
fn overlays_replace_and_remove_and_follow_merges() {
    let edit = |id: u32, field: &str, old: &str, value: &str| Edit {
        kind: WORK.into(),
        id,
        field: field.into(),
        old: old.into(),
        value: value.into(),
        ..Edit::default()
    };
    let edits = [
        edit(5, "main_character", "Mira Tolander", "Mira Tollander"),
        edit(5, "main_character", "Emil Falk", ""),
        edit(5, "main_character", "", "Olaf Dahl"),
        edit(5, "main_character", "Olaf Dahl", "Olaf Dahlberg"),
        edit(5, MERGED, "", "6"),
        edit(6, MERGED, "", "7"),
        edit(8, MERGED, "", "9"),
        edit(9, MERGED, "", "8"),
    ];
    let overlay = Overlay::of(edits.into_iter());
    let values = overlay.about(WORK, 5).filter(|edit| edit.field == "main_character");
    let values: Vec<&str> = values.map(|edit| edit.value.as_str()).collect();
    assert_eq!(values, ["Mira Tollander", "Olaf Dahlberg"]);
    let mut shown = overlay.edits(Kind::Work, 5).iter();
    assert!(shown.any(|edit| edit.removed && edit.value == "Emil Falk"));
    assert_eq!(overlay.merged_into(Kind::Work, 5), Some(7));
    assert_eq!(overlay.merged_into(Kind::Work, 8), None, "a circle leads nowhere");
}

#[test]
fn two_instances_follow_each_others_edits() {
    let directory = scratch("shared-edits");
    let publish = |batch: &str, value: &str| Record::Publish {
        added: 1,
        batch: batch.into(),
        editor: "Olaf".into(),
        edits: vec![Edit {
            kind: WORK.into(),
            id: 5,
            field: "main_character".into(),
            value: value.into(),
            ..Edit::default()
        }],
    };
    let mut blue = Store::open(&directory).unwrap();
    let mut green = Store::open(&directory).unwrap();
    blue.append(vec![publish("first", "Mira Tolander")]).unwrap();
    green.append(vec![publish("second", "Emil Falk")]).unwrap();
    blue.catch_up().unwrap();
    let batches = |store: &Store| {
        let entries = store.entries.iter().map(|entry| entry.batch.clone());
        entries.collect::<Vec<_>>()
    };
    assert_eq!(batches(&blue), ["first", "second"]);
    assert_eq!(batches(&green), ["first", "second"]);
    assert_eq!(blue.position(), green.position());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn old_logs_are_migrated_with_undos_and_decisions() {
    let old = scratch("old-edits");
    let new = scratch("new-edits");
    fs::create_dir_all(old.join("images/waiting")).unwrap();
    fs::write(old.join("images/a.160.avif"), "image").unwrap();
    fs::write(old.join(KEY), "hash").unwrap();
    let entry = |batch: &str, value: &str, added: u64| {
        json!({ "batch": batch, "editor": "e1", "added": added, "kind": "work", "id": 5,
            "field": "tag", "value": value })
        .to_string()
    };
    let lines = [
        entry("b1", "Sea", 10),
        entry("b1", "Ships", 10),
        entry("b2", "Storms", 20),
        json!({ "undo": "b1", "places": [1], "added": 30 }).to_string(),
        json!({ "undo": "b2", "added": 31 }).to_string(),
    ];
    fs::write(old.join("edits.jsonl"), lines.join("\n") + "\n").unwrap();
    let suggestion = json!({ "batch": "s1", "editor": "e2", "added": 15, "note": "",
        "edits": [{ "kind": "work", "id": 5, "field": "tag", "value": "Gulls" },
                  { "kind": "work", "id": 5, "field": "tag", "value": "Waves" }],
        "checks": ["open", "open"] });
    let decided = json!({ "decided": "s1", "places": [0], "added": 16 });
    fs::write(old.join("suggestions.jsonl"), format!("{suggestion}\n{decided}\n"))
        .unwrap();

    assert_eq!(migrate(&old, &new).unwrap(), 6);
    assert!(migrate(&old, &new).is_err(), "never twice");
    let store = Store::open(&new).unwrap();
    let active: Vec<&str> =
        store.active().map(|entry| entry.edit.value.as_str()).collect();
    assert_eq!(active, ["Sea"]);
    assert_eq!(store.waiting[0].places, [1]);
    assert!(new.join("images/a.160.avif").exists() && new.join(KEY).exists());
    fs::remove_dir_all(old).unwrap();
    fs::remove_dir_all(new).unwrap();
}

#[test]
fn the_export_is_published_like_a_crawl_dump() {
    let directory = scratch("export");
    write_export(&directory, "{\"field\":\"title\"}\n").unwrap();
    let first = fs::read_link(directory.join("current")).unwrap();
    write_export(&directory, "{\"field\":\"summary\"}\n").unwrap();
    write_export(&directory, "{\"field\":\"tag\"}\n").unwrap();
    let current = directory.join("current");
    let exported = current.join(EXPORTED);
    let mode = fs::metadata(&exported).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o644);
    assert_eq!(fs::read_to_string(&exported).unwrap(), "{\"field\":\"tag\"}\n");
    let manifest: Value =
        serde_json::from_slice(&fs::read(current.join(MANIFEST)).unwrap()).unwrap();
    assert_eq!(manifest["counts"]["edits"], 1);
    assert_eq!(manifest["files"][0]["size"], 16);
    let names =
        fs::read_dir(&directory).unwrap().flatten().map(|entry| entry.file_name());
    let dumps = names.filter(|name| name.to_string_lossy().starts_with(".dump-"));
    assert_eq!(dumps.count(), 2);
    assert!(!directory.join(first).exists());
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn dates_are_written_as_days() {
    assert_eq!(date(0), "1970-01-01");
    assert_eq!(date(951_782_400), "2000-02-29");
    assert_eq!(date(1_797_513_018), "2026-12-17");
}

#[tokio::test]
async fn agents_read_pages_and_suggest_edits_over_mcp() {
    let test = Test::new().await;
    let router =
        Router::new().route_service("/mcp", crate::mcp::service(test.edits.clone()));
    let call = |tool, arguments| crate::tests::call_tool(router.clone(), tool, arguments);

    let page =
        call("get_page", json!({ "kind": "work", "id": "12", "language": "en" })).await;
    assert_eq!(page["structuredContent"]["id"], 12, "{page}");
    let arguments = json!({ "kind": "work", "id": "12", "include_editions": false });
    let short = call("get_page", arguments).await;
    assert_eq!(short["structuredContent"]["editions"], json!([]), "{short}");

    let edit = json!({
        "kind": "work",
        "id": 12,
        "field": "setting_place",
        "value": "Harbour Lane",
        "source": "https://example.org/harbour-lane",
    });
    let stale = json!({
        "kind": "work",
        "id": 12,
        "field": "title",
        "old": "A Title Nobody Gave It",
        "value": "Another Title",
        "language": "en",
        "source": "https://example.org/title",
    });
    let suggested = call("suggest_edits", json!({ "edits": [stale, edit] })).await;
    let answer = &suggested["structuredContent"];
    assert_eq!(
        (answer["waiting"].clone(), answer["kept"].clone()),
        (json!(true), json!([1]))
    );
    let refusal = &answer["refused"][0];
    assert_eq!(refusal["index"], 0, "{suggested}");
    let message = refusal["message"].as_str().expect("message");
    assert!(message.contains("not on the page any more: it is now \""), "{message}");
    assert!(answer["limits"]["batches_left_today"].as_u64().is_some(), "{answer}");
    assert_eq!(test.edits.store.lock().await.waiting.len(), 1);

    let batch = answer["batch"].clone();
    let status = call("edit_status", json!({ "batch": batch })).await;
    assert_eq!(status["structuredContent"]["waiting"], json!([0]), "{status}");
    let guide = call("catalogue_info", json!({ "about": "editing" })).await;
    assert!(
        guide["structuredContent"]["fields"].as_array().is_some_and(|all| all.len() > 20)
    );

    let wrong = json!({ "edits": [{ "kind": "work", "id": 12, "field": "colour" }] });
    assert_eq!(call("suggest_edits", wrong).await["isError"], true);

    let cover = include_bytes!("../../static/thumbnail.jpg");
    let image = json!({ "base64": STANDARD.encode(cover) });
    let first = call("upload_image", image.clone()).await;
    let name = first["structuredContent"]["image"].as_str().expect("an image name");
    assert!(test.edits.uploads().join(format!("{name}.jpg")).exists());
    let second = call("upload_image", image).await;
    assert_eq!(second["structuredContent"], first["structuredContent"]);
}

#[tokio::test]
async fn translations_wait_until_taken_and_end_in_the_project() {
    let test = Test::new().await;
    let project = |german: Value| {
        let texts = json!([
            { "key": "about", "text": "About" },
            { "key": "back", "text": "Back" },
        ]);
        json!({ "texts": texts, "languages": { "de": german } })
    };
    test.edits.translations.load("android", project(json!({ "back": "Zurück" })));
    let batch = |text: &str| json!({ "project": "android", "language": "de", "texts": { "about": text } });
    let path = "/translations/android/de";
    let shown = async || test.send("", path, None).await.1["translated"].clone();
    let decide = async |text: &str, changed: Value, take: bool| {
        let place = json!({ "project": "android", "language": "de", "key": "about" });
        let decision = json!([{ "place": place, "text": text, "changed": changed,
            "take": take }]);
        let queue = "/translations/queue";
        test.send(EDIT_KEY, queue, Some(decision.to_string())).await
    };

    for text in ["Über", "Unsinn"] {
        let (status, answer) = test.solved("", "/translations", batch(text)).await;
        assert_eq!((status, &answer["waiting"]), (200, &json!(true)), "{answer}");
    }
    assert_eq!(shown().await, json!({ "back": "Zurück" }), "nothing unchecked shows");
    assert_eq!(test.send("", "/translations/queue", None).await.0, 403);
    let (_, queue) = test.send(EDIT_KEY, "/translations/queue", None).await;
    assert_eq!(queue["waiting"].as_array().unwrap().len(), 2);
    assert_eq!(queue["waiting"][0]["source"], "About");

    decide("Unsinn", Value::Null, false).await;
    assert_eq!(decide("Über", json!("Über Shelf"), true).await.1["errors"], json!([]));
    let (_, queue) = test.send(EDIT_KEY, "/translations/queue", None).await;
    assert_eq!(queue["waiting"], json!([]));
    let accepted = async || test.send("", "/translations/android/accepted", None).await.1;
    assert_eq!(accepted().await, json!({ "de": { "about": "Über Shelf" } }));
    assert_eq!(shown().await["about"], "Über Shelf");
    let (_, overview) = test.send("", "/translations", None).await;
    assert_eq!(overview["android"], json!({ "total": 2, "done": { "de": 2 } }));

    let merged = project(json!({ "about": "Über Shelf", "back": "Zurück" }));
    test.edits.translations.load("android", merged);
    assert_eq!(accepted().await, json!({}));
    let corrected = project(json!({ "about": "Info", "back": "Zurück" }));
    test.edits.translations.load("android", corrected);
    assert_eq!(shown().await["about"], "Info", "a later change in the project stays");

    assert_eq!(test.solved(EDIT_KEY, "/translations", batch("Infos")).await.0, 200);
    assert_eq!(shown().await["about"], "Infos", "the key needs no review");
    let broken = batch("Siehe https://example.com");
    let (status, answer) = test.solved("", "/translations", broken).await;
    assert_eq!((status, &answer["errors"][0]["key"]), (422, &json!("about")));
}
