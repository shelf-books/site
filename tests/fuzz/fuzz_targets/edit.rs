// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

#![no_main]

use libfuzzer_sys::fuzz_target;
use site::{Checked, Edit, Source};

fuzz_target!(|data: &[u8]| {
    let Ok(edit) = serde_json::from_slice::<Edit>(data) else {
        return;
    };
    let _ = edit.flaw();
    let _ = Source::parse(&edit.source);
});
