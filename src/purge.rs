// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use reqwest::Client;
use serde_json::json;
use std::{env, fs, path::Path, sync::LazyLock, time::Duration};

pub const CATALOGUE: &str = "shlf-catalogue";
pub const API: &str = "api";
const PURGED: &str = "purged";
const SWITCH_DELAY: Duration = Duration::from_secs(30);
const TAGS_PER_REQUEST: usize = 30;

static CLIENT: LazyLock<Client> = LazyLock::new(|| {
    let client = Client::builder().timeout(Duration::from_secs(20)).https_only(true);
    client.build().expect("client is valid")
});

/// What the pages are made of: the code and templates that write them, see `build.rs`,
/// and the catalogue.
pub fn served(release: &str) -> String {
    format!("{}-{release}", env!("PAGES_HASH"))
}

pub async fn pages_of(release: &str) {
    let served = served(release);
    if is_noted(Path::new(PURGED), &served) {
        return;
    }
    tokio::time::sleep(SWITCH_DELAY).await;
    if !tags(&[CATALOGUE.into(), API.into()]).await {
        return;
    }
    if let Err(error) = fs::write(PURGED, served) {
        eprintln!("cannot note the purge: {error}");
    }
}

pub fn is_noted(file: &Path, served: &str) -> bool {
    fs::read_to_string(file).is_ok_and(|known| known == served)
}

fn credentials() -> Option<(String, String)> {
    let zone = env::var("CLOUDFLARE_ZONE").ok()?;
    let token = fs::read_to_string(env::var("CLOUDFLARE_TOKEN_FILE").ok()?).ok()?;
    Some((zone, token.trim().to_string()))
}

pub async fn tags(tags: &[String]) -> bool {
    let Some((zone, token)) = credentials() else { return false };
    let address =
        format!("https://api.cloudflare.com/client/v4/zones/{zone}/purge_cache");
    let mut is_purged = true;
    for chunk in tags.chunks(TAGS_PER_REQUEST) {
        let request =
            CLIENT.post(&address).bearer_auth(&token).json(&json!({ "tags": chunk }));
        let answer = request.send().await;
        if !answer.is_ok_and(|answer| answer.status().is_success()) {
            eprintln!("cannot purge {} tags", chunk.len());
            is_purged = false;
        }
    }
    is_purged
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_are_noted_once_for_their_code_and_release() {
        let file = env::temp_dir().join(format!("site-purged-{}", std::process::id()));
        assert!(!is_noted(&file, "a1 release-1"));
        fs::write(&file, "a1 release-1").expect("note");
        assert!(is_noted(&file, "a1 release-1"));
        assert!(!is_noted(&file, "b2 release-1"), "new pages");
        assert!(!is_noted(&file, "a1 release-2"), "a new catalogue");
        fs::remove_file(file).ok();
    }
}
