/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

// Wash: soft radial blobs of colour laid over a surface that shows the desktop through it, the
// header of a page tinted by the colours of the artwork above. Each blob is an ellipse around
// its centre, its colour fading to nothing at the reach, and the blobs stack the way CSS
// background layers do: the first laid reads on top of the ones after it. The result stays
// see-through, so the window's own background and the desktop behind it read through, and a
// dither keeps the dark fades from banding.
//
// params[i*4..]   blob i: the centre x and y, then the reach x and y, each as a share of the
//                 surface's width and height
// params[3].x     how many blobs the wash carries, up to 4
// colors[0..3]    the blobs' colours, straight alpha sRGB

// Lays `color` fading from its centre out to `radii` over `under`, the way a translucent sheet
// settles on the ones beneath it.
fn blob(
    under: vec4<f32>,
    center: vec2<f32>,
    radii: vec2<f32>,
    color: vec4<f32>,
    uv: vec2<f32>,
) -> vec4<f32> {
    let reach = length((uv - center) / max(radii, vec2<f32>(1e-4)));
    let a = color.a * (1.0 - smoothstep(0.0, 1.0, reach));
    let total = a + under.a * (1.0 - a);
    let rgb = (color.rgb * a + under.rgb * under.a * (1.0 - a)) / max(total, 1e-4);
    return vec4<f32>(rgb, total);
}

fn shade(input: ShaderInput) -> vec4<f32> {
    let count = i32(input.params[3].x);
    // The blobs are painted from the bottom up, so the first colour laid reads on top.
    var out = vec4<f32>(0.0);
    if count > 2 {
        out = blob(out, input.params[2].xy, input.params[2].zw, input.colors[2], input.uv);
    }
    if count > 1 {
        out = blob(out, input.params[1].xy, input.params[1].zw, input.colors[1], input.uv);
    }
    if count > 0 {
        out = blob(out, input.params[0].xy, input.params[0].zw, input.colors[0], input.uv);
    }
    return vec4<f32>(dither(out.rgb, input.frag_coord), out.a);
}
