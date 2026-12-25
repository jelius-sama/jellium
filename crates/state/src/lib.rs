/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

//! The app's state: entities that hold what the views draw and the async work behind them.

pub mod system;
pub mod toast;

pub use system::{MediaCommand, NowPlaying, SystemEvent, SystemState};
pub use toast::{Kind, Toast, ToastAction, Toasts};
