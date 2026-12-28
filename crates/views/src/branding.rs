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
/// The side length the app logo is rasterized at for the About screen hero card.
const LOGO_SIDE: u32 = 256;

/// The brand icon, rasterized in its own colors once at startup.
struct Mark(Arc<RenderImage>);

impl Global for Mark {}

/// The brand wordmark, rasterized in its own colors once at startup.
struct Wordmark(Arc<RenderImage>);

impl Global for Wordmark {}

/// The full square app logo, rasterized in its own colors once at startup.
struct Logo(Arc<RenderImage>);

impl Global for Logo {}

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
    let logo = match rasterize(include_bytes!("../../../assets/branding/logo.svg"), LOGO_SIDE) {
        Ok(logo) => logo,
        Err(err) => {
            eprintln!("[branding] {}", err);
            return;
        }
    };
    cx.set_global(Logo(Arc::new(logo)));
}

/// The brand icon, or `None` when it failed to be made and the views draw without it.
pub fn mark(cx: &App) -> Option<Arc<RenderImage>> {
    let Mark(mark) = match cx.try_global::<Mark>() {
        Some(mark) => mark,
        None => return None,
    };
    return Some(mark.clone());
}

/// The brand wordmark, or `None` when it failed to be made and the views draw without it.
pub fn wordmark(cx: &App) -> Option<Arc<RenderImage>> {
    let Wordmark(wordmark) = match cx.try_global::<Wordmark>() {
        Some(wordmark) => wordmark,
        None => return None,
    };
    return Some(wordmark.clone());
}

/// The square app logo, or `None` when it failed to be made and the views draw without it.
pub fn logo(cx: &App) -> Option<Arc<RenderImage>> {
    let Logo(logo) = match cx.try_global::<Logo>() {
        Some(logo) => logo,
        None => return None,
    };
    return Some(logo.clone());
}

/// Renders the brand svg in its own colors at `side` wide, its height following the svg's
/// own shape.
fn rasterize(svg: &[u8], side: u32) -> Result<RenderImage, String> {
    // The wordmark writes the app's name in text, and usvg draws text only from the fonts
    // it is handed: the bundled Inter first, so the mark always draws in the face the
    // design names, and the desktop's own fonts behind it for anything else.
    let mut options = Options::default();
    options.fontdb_mut().load_font_data(
        include_bytes!("../../../assets/fonts/Inter-Regular.ttf").to_vec(),
    );
    options
        .fontdb_mut()
        .load_font_data(include_bytes!("../../../assets/fonts/Inter-Bold.ttf").to_vec());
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
    // resvg keeps the pixels premultiplied RGBA, and the renderer reads a frame as
    // straight-alpha BGRA, so every pixel goes through the swap the svg renderer uses,
    // which reorders and un-premultiplies in one pass.
    let mut rgba = pixmap.take();
    for pixel in rgba.as_chunks_mut::<4>().0 {
        gpui::swap_rgba_pa_to_bgra(pixel);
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
        let wordmark = match rasterize(include_bytes!("../../../assets/branding/brand.svg"), WORDMARK_SIDE) {
            Ok(wordmark) => wordmark,
            Err(err) => panic!("the wordmark did not rasterize: {err}"),
        };
        // The wordmark's name draws in the bundled Inter, so the region past the icon
        // carries ink even on a desktop without a single font of its own.
        let bytes = match wordmark.as_bytes(0) {
            Some(bytes) => bytes,
            None => panic!("the wordmark carries no frame"),
        };
        let width = wordmark.size(0).width.0 as usize;
        let inked = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter(|(index, pixel)| index % width >= 140 && pixel[3] > 0)
            .count();
        assert!(inked > 0, "the wordmark's text drew no ink");
        match rasterize(include_bytes!("../../../assets/branding/logo.svg"), LOGO_SIDE) {
            Ok(_) => {}
            Err(err) => panic!("the logo did not rasterize: {err}"),
        }
    }
}
