/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

//! Every shader under `shaders/` must register. GPUI validates a source with naga when it
//! registers it, and a source that fails validation is logged once at paint time and then
//! paints nothing, so a broken shader would show as a missing surface rather than an error.
//! This runs that check where the project can: headless, on every test run.

use gpui::{Shader, ShaderSource};

#[test]
fn every_shader_registers() {
    let dir = match std::fs::read_dir("shaders") {
        Ok(dir) => dir,
        Err(err) => panic!("the shaders directory could not be read: {err}"),
    };
    let mut checked = 0;
    for entry in dir {
        let path = match entry {
            Ok(entry) => entry.path(),
            Err(err) => panic!("a shader entry could not be read: {err}"),
        };
        if !path.is_file() {
            continue;
        }
        let name = match path.file_name() {
            Some(name) => name.to_string_lossy().into_owned(),
            None => continue,
        };
        let source = match std::fs::read_to_string(&path) {
            Ok(source) => source,
            Err(err) => panic!("{} could not be read: {err}", name),
        };
        let result = Shader::new(ShaderSource::new(name.clone(), source));
        match result {
            Ok(_) => checked += 1,
            Err(err) => panic!("{name} did not register: {err:?}"),
        }
    }
    assert!(checked > 0, "no shaders were found under shaders/");
}
