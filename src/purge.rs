use reqwest::Client;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{env, fs, path::Path, sync::LazyLock, time::Duration};

pub const CATALOGUE: &str = "shlf-catalogue";
const PURGED: &str = "purged";
const SWITCH_DELAY: Duration = Duration::from_secs(30);
const TAGS_PER_REQUEST: usize = 30;

static CLIENT: LazyLock<Client> = LazyLock::new(|| {
    let client = Client::builder().timeout(Duration::from_secs(20)).https_only(true);
    client.build().expect("client is valid")
});

static BUILD: LazyLock<String> = LazyLock::new(|| {
    let program = fs::read("/proc/self/exe").expect("the program is readable");
    crate::edits::hex(&Sha256::digest(program)[..8])
});

pub async fn pages_of(release: &str) {
    let served = format!("{} {release}", *BUILD);
    if is_purged(Path::new(PURGED), &served) {
        return;
    }
    tokio::time::sleep(SWITCH_DELAY).await;
    if !tags(&[CATALOGUE.into()]).await {
        return;
    }
    if let Err(error) = fs::write(PURGED, served) {
        eprintln!("cannot note the purge: {error}");
    }
}

fn is_purged(file: &Path, served: &str) -> bool {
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
    fn pages_are_purged_once_for_a_build_and_release() {
        let file = env::temp_dir().join(format!("site-purged-{}", std::process::id()));
        assert!(!is_purged(&file, "a1 release-1"));
        fs::write(&file, "a1 release-1").expect("note");
        assert!(is_purged(&file, "a1 release-1"));
        assert!(!is_purged(&file, "b2 release-1"), "a new build");
        assert!(!is_purged(&file, "a1 release-2"), "a new catalogue");
        fs::remove_file(file).ok();
    }
}
