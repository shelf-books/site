// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

use super::assets::ASSETS;

const PLAIN: &str = "brown";

/// The addresses of a drawn object in `static/art_*`, for dark and light pages.
pub fn drawing(name: &str) -> Option<[String; 2]> {
    let address = |theme| {
        let start = format!("art_{}_{theme}.", name.replace('-', "_"));
        let asset = ASSETS.iter().find(|asset| asset.name.starts_with(&start))?;
        Some(format!("/assets/{}", asset.name))
    };
    Some([address("dark")?, address("light")?])
}

/// The colour of the tile a subject or page is shown on, one of those in `style.css`.
pub fn tone(name: &str) -> &'static str {
    match name {
        "fantasy" | "epic-fantasy" | "paranormal" | "spirituality" | "folklore"
        | "young-adult" | "psychology" | "religion" | "graphic-novel" | "translate" => {
            "violet"
        }
        "mystery" | "cozy-mystery" | "crime" | "true-crime" | "thriller" | "health"
        | "travel" | "society" | "search" | "privacy" => "teal",
        "romance"
        | "contemporary-romance"
        | "historical-romance"
        | "regency-romance"
        | "drama"
        | "horror"
        | "politics"
        | "cooking" => "rose",
        "science-fiction" | "space-opera" | "science" | "technology" | "mathematics"
        | "dystopian" | "business" | "languages" | "series" => "blue",
        "childrens" | "picture-book" | "parenting" | "humor" | "acclaimed"
        | "bestseller" | "music" | "education" | "edit" => "gold",
        "nature" | "sports" | "adventure" | "western" | "war-history" | "war-fiction"
        | "economics" | "self-help" => "green",
        _ => PLAIN,
    }
}

/// The colour of the first subject that has one of its own.
pub fn tone_of<'a>(subjects: impl Iterator<Item = &'a str>) -> &'static str {
    subjects.map(tone).find(|tone| *tone != PLAIN).unwrap_or(PLAIN)
}
