// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use super::not_found;
use axum::{
    extract::Path,
    http::{HeaderMap, HeaderValue, header},
    response::{IntoResponse, Response},
};

pub const CACHE: &str = "public, max-age=31536000, immutable";

pub struct Asset {
    pub name: &'static str,
    pub extension: &'static str,
    pub plain: &'static [u8],
    pub brotli: Option<&'static [u8]>,
    pub gzip: Option<&'static [u8]>,
}

include!(concat!(env!("OUT_DIR"), "/assets/assets.rs"));

pub async fn asset(Path(file): Path<String>, headers: HeaderMap) -> Response {
    let found = ASSETS.iter().find(|asset| asset.name == file);
    let Some(asset) = found else { return not_found() };
    let accepted = headers.get(header::ACCEPT_ENCODING);
    let accepted = accepted.and_then(|value| value.to_str().ok()).unwrap_or_default();
    let (encoding, body) = match (asset.brotli, asset.gzip) {
        (Some(brotli), _) if accepted.contains("br") => (Some("br"), brotli),
        (_, Some(gzip)) if accepted.contains("gzip") => (Some("gzip"), gzip),
        _ => (None, asset.plain),
    };
    let mut response = (
        [
            (header::CONTENT_TYPE, content_type(asset.extension)),
            (header::CACHE_CONTROL, CACHE),
            (header::VARY, "Accept-Encoding"),
        ],
        body,
    )
        .into_response();
    if let Some(encoding) = encoding {
        let encoding = HeaderValue::from_static(encoding);
        response.headers_mut().insert(header::CONTENT_ENCODING, encoding);
    }
    response
}

fn content_type(extension: &str) -> &'static str {
    match extension {
        "css" => "text/css; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "svg" => "image/svg+xml",
        "woff2" => "font/woff2",
        "avif" => "image/avif",
        "webp" => "image/webp",
        "jpg" => "image/jpeg",
        _ => "application/octet-stream",
    }
}

pub fn current(file: &str) -> String {
    let (stem, extension) = (file.split('.').next(), file.rsplit('.').next());
    let found = ASSETS.iter().find(|asset| {
        asset.name.split('.').next() == stem && Some(asset.extension) == extension
    });
    format!("/assets/{}", found.map_or(file, |asset| asset.name))
}
