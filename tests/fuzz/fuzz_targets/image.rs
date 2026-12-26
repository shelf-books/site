// Copyright the Shelf contributors
// SPDX-License-Identifier: MIT

#![no_main]

use libfuzzer_sys::fuzz_target;
use std::sync::LazyLock;
use tokio::runtime::{Builder, Runtime};

static RUNTIME: LazyLock<Runtime> = LazyLock::new(|| {
    Builder::new_current_thread()
        .build()
        .expect("runtime starts")
});

fuzz_target!(|data: &[u8]| {
    let _ = RUNTIME.block_on(site::cleaned(data.to_vec().into()));
});
