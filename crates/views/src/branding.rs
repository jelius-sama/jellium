/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use std::sync::Arc;

use gpui::{App, Global, RenderImage};
use image::{Frame, RgbaImage};
use resvg::tiny_skia::{Pixmap, Transform};
use usvg::{Options, Tree};

/// The side length the brand icon is rasterized at, which leaves room for the sizes every
/// view shows it at on a 2x display.
const MARK_SIDE: u32 = 256;
/// The width the wordmark is rasterized at, the wider of the two for the longer it is.
const WORDMARK_SIDE: u32 = 512;

/// The brand icon, rasterized in its own colors once at startup.
struct Mark(Arc<RenderImage>);

impl Global for Mark {}

/// The brand wordmark, rasterized in its own colors once at startup.
struct Wordmark(Arc<RenderImage>);

impl Global for Wordmark {}

/// Rasterizes the brand icon and the wordmark once, so every view can draw them with `img()`.
/// The `svg()` element would flatten the marks to a single color, since it tints the alpha
/// mask of an svg with the text color, and the marks are drawn in several.
pub fn install(cx: &mut App) {
    if cx.try_global::<Mark>().is_some() {
        return;
    }
    let mark = match rasterize(include_bytes!("../../../assets/branding/icon.svg"), MARK_SIDE) {
        Ok(mark) => mark,
        Err(err) => {
            eprintln!("[branding] {}", err);
            return;
        }
    };
    cx.set_global(Mark(Arc::new(mark)));
    let wordmark =
        match rasterize(include_bytes!("../../../assets/branding/brand.svg"), WORDMARK_SIDE) {
            Ok(wordmark) => wordmark,
            Err(err) => {
                eprintln!("[branding] {}", err);
                return;
            }
        };
    cx.set_global(Wordmark(Arc::new(wordmark)));
}

/// The brand icon, or `None` when it failed to be made and the views draw without it.
pub fn mark(cx: &App) -> Option<Arc<RenderImage>> {
    let Mark(mark) = cx.try_global::<Mark>()?;
    return Some(mark.clone());
}

/// The brand wordmark, or `None` when it failed to be made and the views draw without it.
pub fn wordmark(cx: &App) -> Option<Arc<RenderImage>> {
    let Wordmark(wordmark) = cx.try_global::<Wordmark>()?;
    return Some(wordmark.clone());
}

/// Renders the brand svg in its own colors at `side` wide, its height following the svg's
/// own shape.
fn rasterize(svg: &[u8], side: u32) -> Result<RenderImage, String> {
    // The wordmark writes the app's name in text, and usvg draws text only from the fonts
    // it is handed, so the desktop's own fonts go into the options. A desktop without any
    // draws the word blank rather than failing the mark.
    let mut options = Options::default();
    options.fontdb_mut().load_system_fonts();
    let tree = match Tree::from_data(svg, &options) {
        Ok(tree) => tree,
        Err(err) => return Err(format!("the app mark is not valid svg: {err}")),
    };
    let scale = side as f32 / tree.size().width();
    let height = (tree.size().height() * scale).round().max(1.) as u32;
    let mut pixmap = match Pixmap::new(side, height) {
        Some(pixmap) => pixmap,
        None => return Err("the app mark could not be rasterized".to_owned()),
    };
    resvg::render(
        &tree,
        Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    // resvg keeps the pixels premultiplied, which an `image` frame cannot carry, so every
    // pixel goes back to straight alpha first.
    let mut rgba = Vec::with_capacity((side * height * 4) as usize);
    for pixel in pixmap.pixels() {
        let color = pixel.demultiply();
        rgba.extend_from_slice(&[color.red(), color.green(), color.blue(), color.alpha()]);
    }
    let frame = match RgbaImage::from_raw(side, height, rgba) {
        Some(buffer) => Frame::new(buffer),
        None => return Err("the app mark rasterized to the wrong shape".to_owned()),
    };
    return Ok(RenderImage::new(vec![frame]));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_and_the_wordmark_rasterize() {
        match rasterize(include_bytes!("../../../assets/branding/icon.svg"), MARK_SIDE) {
            Ok(_) => {}
            Err(err) => panic!("the icon did not rasterize: {err}"),
        }
        match rasterize(include_bytes!("../../../assets/branding/brand.svg"), WORDMARK_SIDE) {
            Ok(_) => {}
            Err(err) => panic!("the wordmark did not rasterize: {err}"),
        }
    }
}
