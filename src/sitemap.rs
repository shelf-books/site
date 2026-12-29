// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use crate::{data, data::Snapshot, pages::not_found, purge};
use axum::{
    extract::Path,
    http::header,
    response::{IntoResponse, Response},
};
use std::{collections::HashSet, env, fs, io, path::PathBuf, time::Duration};

const SITE: &str = "https://shlf.bid";
/// Google indexed at most 157,000 of the 15 million pages listed before.
const BOOKS_PER_LANGUAGE: usize = 5_000;
const PAGES: [&str; 7] =
    ["/", "/api", "/docs", "/lost-books", "/translate", "/privacy", "/terms"];
const CACHE: &str = "public, max-age=600, s-maxage=86400";
const WRITTEN: &str = "written";
const CHECK_INTERVAL: Duration = Duration::from_secs(60);

struct Entry {
    link: String,
    image: Option<String>,
}

fn directory() -> PathBuf {
    env::var_os("SITEMAP_DIR").map_or_else(|| "sitemaps".into(), PathBuf::from)
}

pub fn keep_written() {
    tokio::spawn(async {
        let mut written = String::new();
        loop {
            if let Some(snapshot) = data::current()
                && snapshot.books.release != written
            {
                written = snapshot.books.release.clone();
                let task = tokio::task::spawn_blocking(move || {
                    write_once(&snapshot, &directory())
                });
                if let Ok(Err(error)) = task.await {
                    eprintln!("cannot write the sitemaps: {error}");
                }
            }
            tokio::time::sleep(CHECK_INTERVAL).await;
        }
    });
}

pub async fn index() -> Response {
    xml(directory().join("sitemap.xml")).await
}

pub async fn file(Path(name): Path<String>) -> Response {
    if name.contains('/') || name.starts_with('.') || !name.ends_with(".xml") {
        return not_found();
    }
    xml(directory().join("sitemap").join(name)).await
}

async fn xml(file: PathBuf) -> Response {
    let Ok(content) = tokio::fs::read(file).await else { return not_found() };
    let headers = [
        (header::CONTENT_TYPE, "application/xml; charset=utf-8"),
        (header::CACHE_CONTROL, CACHE),
    ];
    (headers, content).into_response()
}

fn write_once(snapshot: &Snapshot, directory: &std::path::Path) -> io::Result<()> {
    let note = directory.join(WRITTEN);
    let served = purge::served(&snapshot.books.release);
    if purge::is_noted(&note, &served) {
        return Ok(());
    }
    write(snapshot, directory)?;
    fs::write(note, served)
}

pub fn write(snapshot: &Snapshot, directory: &std::path::Path) -> io::Result<()> {
    let files = directory.join("sitemap.new");
    let _ = fs::remove_dir_all(&files);
    fs::create_dir_all(&files)?;

    let pages = PAGES.map(|page| Entry { link: page.into(), image: None });
    fs::write(files.join("pages.xml"), document("urlset", &pages))?;
    let mut names = vec!["pages.xml".to_string()];
    for language in 0..snapshot.books.languages.len() as u8 {
        let code = snapshot.books.code(language);
        let mut seen = HashSet::new();
        let tags = snapshot.books.languages[usize::from(language)].tags.iter();
        let tags = tags.filter(|tag| tag.works > 0);
        let tags = tags.map(|tag| format!("/tag/{}/{code}", tag.slug));
        let lists = std::iter::once(format!("/language/{code}"))
            .chain(
                ["recent", "series", "rated"].map(|list| format!("/books/{list}/{code}")),
            )
            .chain(tags);
        let mut listed_pages: Vec<Entry> =
            lists.map(|link| Entry { link, image: None }).collect();
        let listed = snapshot.books.listed(language).iter().take(BOOKS_PER_LANGUAGE);
        for entry in listed.flat_map(|&number| entries(snapshot, number)) {
            if seen.insert(entry.link.clone()) {
                listed_pages.push(entry);
            }
        }
        let name = format!("{code}-0.xml");
        fs::write(files.join(&name), document("urlset", &listed_pages))?;
        names.push(name);
    }

    let index =
        names.iter().map(|name| Entry { link: format!("/sitemap/{name}"), image: None });
    let index = document("sitemapindex", &index.collect::<Vec<_>>());
    fs::write(directory.join("sitemap.xml.new"), index)?;
    let _ = fs::remove_dir_all(directory.join("sitemap"));
    fs::rename(&files, directory.join("sitemap"))?;
    fs::rename(directory.join("sitemap.xml.new"), directory.join("sitemap.xml"))
}

fn entries(snapshot: &Snapshot, number: u32) -> Vec<Entry> {
    let (edition, card) = snapshot.card(number);
    let code = snapshot.code(edition);
    let cover = snapshot.cover_path(edition).map(|path| format!("{path}/320.avif"));
    let mut entries = vec![Entry {
        link: format!("/book/{}/{code}", snapshot.id(edition)),
        image: cover,
    }];
    if let Some(&(author, _)) = snapshot.authors(edition, &card).first() {
        let author = snapshot.author_number(author);
        let photo = snapshot.photo_path(author).map(|path| format!("{path}/192.avif"));
        entries.push(Entry { link: format!("/author/{author}/{code}"), image: photo });
    }
    if let Some(series) = snapshot.series_of(edition) {
        entries
            .push(Entry { link: format!("/series/{}/{code}", series.id), image: None });
    }
    entries
}

fn document(tag: &str, entries: &[Entry]) -> String {
    let item = if tag == "urlset" { "url" } else { "sitemap" };
    let mut document = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<{tag} \
         xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\" \
         xmlns:image=\"http://www.google.com/schemas/sitemap-image/1.1\">"
    );
    for Entry { link, image } in entries {
        document += &format!("<{item}><loc>{SITE}{link}</loc>");
        if let Some(image) = image {
            document += &format!(
                "<image:image><image:loc>{SITE}{image}</image:loc></image:image>"
            );
        }
        document += &format!("</{item}>");
    }
    document + &format!("</{tag}>")
}
