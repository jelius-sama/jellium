/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

// AGENTS.md requires an explicit `return` wherever a value is handed back, which clippy's
// `needless_return` would otherwise flag on every function. It also forbids the `?`
// operator for error propagation, which `question_mark` would keep asking for.
#![allow(clippy::needless_return, clippy::question_mark)]

//! Reusable UI components, chrome, and helpers shared across screens.

pub mod branding;
pub mod cards;
pub mod chrome;
pub mod dropdown;
pub mod pick;
pub mod sidebar;
