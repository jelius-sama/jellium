/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use gpui::prelude::*;
use gpui::{App, Hsla, Pixels, ShaderInstance, Window};

use crate::shader::Effect;

static WASH: Effect = Effect::new("jellium-wash", include_str!("../shaders/wash.wgsl"));

/// How many blobs one wash carries, the colour slots a shader instance holds.
const MAX_BLOBS: usize = 4;

/// Soft radial tints of colour over a surface that shows the desktop through it, the header of
/// a page tinted by the colours of the artwork above. Each blob sits at a share of the surface's
/// width and height, reaches a share of each side, and lays its colour down fading to nothing
/// at the reach; the first blob reads on top of the ones after it, the way CSS background layers
/// stack. It fills its positioned parent and stays see-through, so the window's own background
/// and the desktop behind it read through it.
#[derive(IntoElement)]
pub struct Wash {
    blobs: Vec<(Hsla, [f32; 2], [f32; 2])>,
    radius: Pixels,
}

impl Wash {
    pub fn new() -> Self {
        Self {
            blobs: Vec::new(),
            radius: Pixels::ZERO,
        }
    }

    /// Lays `color` as one more blob under the ones already added: `center` where its core
    /// sits and `radii` how far it reaches, each as a share of the surface's width and height.
    /// A wash takes at most [`MAX_BLOBS`]; the rest are dropped.
    pub fn blob(mut self, color: impl Into<Hsla>, center: [f32; 2], radii: [f32; 2]) -> Self {
        if self.blobs.len() < MAX_BLOBS {
            self.blobs.push((color.into(), center, radii));
        }
        self
    }

    pub fn corner_radius(mut self, radius: Pixels) -> Self {
        self.radius = radius;
        self
    }
}

impl Default for Wash {
    fn default() -> Self {
        Self::new()
    }
}

impl RenderOnce for Wash {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let count = self.blobs.len();
        let mut params = [0_f32; 16];
        let mut instance = ShaderInstance::at(0.);
        for (index, (color, center, radii)) in self.blobs.into_iter().enumerate() {
            params[index * 4] = center[0];
            params[index * 4 + 1] = center[1];
            params[index * 4 + 2] = radii[0];
            params[index * 4 + 3] = radii[1];
            instance = instance.color(index, color);
        }
        params[12] = count as f32;
        instance = instance.params(0, &params);
        WASH.fill(instance, self.radius)
    }
}
