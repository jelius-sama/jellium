/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::sync::Arc;

use gpui::{App, Global, RenderImage};
use image::{Frame, RgbaImage};
use resvg::tiny_skia::{Pixmap, Transform};
use usvg::Tree;

/// The side length the brand mark is rasterized at, which leaves room for the sizes every
/// view shows it at on a 2x display.
const MARK_SIDE: u32 = 256;

/// The brand mark, rasterized in its own colors once at startup.
struct Mark(Arc<RenderImage>);

impl Global for Mark {}

/// Rasterizes the brand icon once, so every view can draw it with `img()`. The `svg()`
/// element would flatten the mark to a single color, since it tints the alpha mask of an
/// svg with the text color, and the mark is drawn in several.
pub fn install(cx: &mut App) {
    if cx.try_global::<Mark>().is_some() {
        return;
    }
    let mark = match rasterize(include_bytes!("../../../assets/branding/icon.svg")) {
        Ok(mark) => mark,
        Err(err) => {
            eprintln!("[branding] {}", err);
            return;
        }
    };
    cx.set_global(Mark(Arc::new(mark)));
}

/// The brand mark, or `None` when it failed to be made and the views draw without it.
pub fn mark(cx: &App) -> Option<Arc<RenderImage>> {
    let Mark(mark) = cx.try_global::<Mark>()?;
    return Some(mark.clone());
}

/// Renders the brand svg in its own colors at [`MARK_SIDE`].
fn rasterize(svg: &[u8]) -> Result<RenderImage, String> {
    let tree = match Tree::from_data(svg, &usvg::Options::default()) {
        Ok(tree) => tree,
        Err(err) => return Err(format!("the app mark is not valid svg: {err}")),
    };
    let mut pixmap = match Pixmap::new(MARK_SIDE, MARK_SIDE) {
        Some(pixmap) => pixmap,
        None => return Err("the app mark could not be rasterized".to_owned()),
    };
    let scale = MARK_SIDE as f32 / tree.size().width();
    resvg::render(
        &tree,
        Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    // resvg keeps the pixels premultiplied, which an `image` frame cannot carry, so every
    // pixel goes back to straight alpha first.
    let mut rgba = Vec::with_capacity((MARK_SIDE * MARK_SIDE * 4) as usize);
    for pixel in pixmap.pixels() {
        let color = pixel.demultiply();
        rgba.extend_from_slice(&[color.red(), color.green(), color.blue(), color.alpha()]);
    }
    let frame = match RgbaImage::from_raw(MARK_SIDE, MARK_SIDE, rgba) {
        Some(buffer) => Frame::new(buffer),
        None => return Err("the app mark rasterized to the wrong shape".to_owned()),
    };
    return Ok(RenderImage::new(vec![frame]));
}
