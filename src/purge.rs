use reqwest::Client;
use serde_json::json;
use std::{env, fs, sync::LazyLock, time::Duration};

pub const CATALOGUE: &str = "shlf-catalogue";
const TAGS_PER_REQUEST: usize = 30;

static CLIENT: LazyLock<Client> = LazyLock::new(|| {
    let client = Client::builder().timeout(Duration::from_secs(20)).https_only(true);
    client.build().expect("client is valid")
});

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
