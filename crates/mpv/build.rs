/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

fn main() {
    #[cfg(feature = "mpv")]
    {
        println!("cargo:rustc-link-lib=mpv");
    }
}
