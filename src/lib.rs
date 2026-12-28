// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

mod api;
mod catalogue;
mod covers;
mod data;
mod edits;
mod mcp;
mod pages;
mod purge;
mod sitemap;
#[cfg(test)]
mod tests;
mod texts;

use reader::views;
pub use {
    covers::cleaned,
    edits::{Checked, Edit, Source},
};

use axum::{Router, routing::get};
use std::path::Path;

pub async fn run() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match arguments[..] {
        ["migrate-edits", old, new] => {
            let count = edits::migrate(Path::new(old), Path::new(new));
            println!("{} records written", count.expect("edits are migrated"));
        }
        ["undo-edits", directory, name] => {
            let count = edits::undo(Path::new(directory), name);
            println!("{} edits undone", count.expect("edits are written"));
        }
        [directory, address] => {
            std::env::set_current_dir(directory).expect("data directory exists");
            serve(address).await;
        }
        _ => {
            let address = std::env::var("SITE_LISTEN");
            serve(&address.unwrap_or_else(|_| "127.0.0.1:8080".into())).await;
        }
    }
}

async fn serve(address: &str) {
    let edits = edits::Edits::open(edits::Settings::from_env()).expect("edits are read");
    edits.start();
    data::keep_updated();
    catalogue::keep_edits_current(edits.clone());
    sitemap::keep_written();
    let listener = tokio::net::TcpListener::bind(address).await.expect("listen");
    let router = Router::new()
        .route("/health", get(|| async { "ok" }))
        .merge(api::router())
        .route_service("/mcp", mcp::service(edits.clone()))
        .merge(pages::router(edits.clone()))
        .merge(edits::router(edits));
    axum::serve(listener, router).await.expect("serve");
}
