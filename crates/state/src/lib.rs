/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

// AGENTS.md requires an explicit `return` wherever a value is handed back, which clippy's
// `needless_return` would otherwise flag on every function. It also forbids the `?`
// operator for error propagation, which `question_mark` would keep asking for.
#![allow(clippy::needless_return, clippy::question_mark)]

//! The app's state: entities that hold what the views draw and the async work behind them.

pub mod toast;

pub use toast::{Kind, Toast, ToastAction, Toasts};
