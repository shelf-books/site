#[allow(dead_code)]
mod data;
mod pages;
#[allow(dead_code)]
mod views;

use axum::{Router, routing::get};

#[tokio::main]
async fn main() {
    let address =
        std::env::var("SITE_LISTEN").unwrap_or_else(|_| "127.0.0.1:8080".into());
    let listener = tokio::net::TcpListener::bind(&address).await.expect("listen");
    let router =
        Router::new().route("/health", get(|| async { "ok" })).merge(pages::router());
    axum::serve(listener, router).await.expect("serve");
}
