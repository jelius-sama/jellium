/*
 * SPDX-License-Identifier: GPL-3.0-or-later
 * Copyright (C) 2026 Jelius Basumatary <personal@jelius.dev>
 */

use gpui::actions;

// The things the app does by name, the way Sonora names its own. Keys reach them through
// the bindings the app installs; menus and buttons dispatch them by type as the chrome
// grows.
actions!(jellium, [Quit, NavigateBack, NavigateForward, CloseDropdown]);
