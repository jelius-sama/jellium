use gpui::{Rgba, rgba};

pub const TARGET_OPACITY: f32 = 0.8;
pub const WINDOW_WIDTH: f32 = 800.0;
pub const WINDOW_HEIGHT: f32 = 600.0;
pub const CARD_BLUR_PX: f32 = 12.0;

pub mod colors {
    pub const BASE: u32 = 0x1e1e2e;
    pub const TEXT: u32 = 0xcdd6f4;
    pub const SUBTEXT: u32 = 0xa6adc8;
    pub const BLUE: u32 = 0x89b4fa;
    pub const MAUVE: u32 = 0xcba6f7;
    pub const RED: u32 = 0xf38ba8;

    pub const SAPPHIRE: u32 = 0x74c7ec;

    pub const CARD_BG: u32 = 0x31324499;
    pub const CARD_BORDER: u32 = 0xcdd6f433;
    pub const RED_TINT: u32 = 0xf38ba8cc;
    pub const BLUE_TINT: u32 = 0x89b4facc;

    pub const INPUT_BG: u32 = 0x45475a99;
    pub const INPUT_BORDER: u32 = 0x6c708666;
    pub const INPUT_BORDER_FOCUS: u32 = 0x89b4fa;
    pub const PLACEHOLDER: u32 = 0xa6adc877;
    pub const ERROR_BG: u32 = 0xf38ba81f;
}

pub fn rgb_with_opacity(hex_rgb: u32, opacity: f32) -> Rgba {
    let alpha = (opacity.clamp(0.0, 1.0) * 255.0).round() as u32;
    return rgba((hex_rgb << 8) | alpha);
}
