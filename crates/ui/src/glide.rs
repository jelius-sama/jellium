use std::cell::RefCell;
use std::mem;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    App, Axis, EntityId, Global, ListState, Pixels, Point, ScrollHandle, SpringConfig, SpringState,
    Window, point, px,
};

use crate::snapped;

/// A scroll position that can be animated by the shared glide controller.
pub trait ScrollPosition: Clone + 'static {
    /// Whether `offset` reads back exactly what `set_offset` wrote, so that any other change
    /// was made by someone else, such as a `Hold` keeping content in place as it reflows.
    const EXACT: bool = false;

    fn offset(&self) -> Point<Pixels>;
    fn set_offset(&self, offset: Point<Pixels>);
    fn max_offset(&self) -> Point<Pixels>;
}

impl ScrollPosition for ScrollHandle {
    const EXACT: bool = true;

    fn offset(&self) -> Point<Pixels> {
        ScrollHandle::offset(self)
    }
    fn set_offset(&self, offset: Point<Pixels>) {
        ScrollHandle::set_offset(self, offset);
    }
    fn max_offset(&self) -> Point<Pixels> {
        ScrollHandle::max_offset(self)
    }
}

impl ScrollPosition for ListState {
    fn offset(&self) -> Point<Pixels> {
        self.scroll_px_offset_for_scrollbar()
    }
    fn set_offset(&self, offset: Point<Pixels>) {
        self.set_offset_from_scrollbar(offset);
    }
    fn max_offset(&self) -> Point<Pixels> {
        self.max_offset_for_scrollbar()
    }
}

const EASE: f32 = 0.14;
const HERTZ: f32 = 180.;
const STALL: Duration = Duration::from_millis(64);
const REST: Pixels = px(0.5);
const SPRING_REST: Pixels = px(0.05);
/// How long a requested frame may take before the glide asks for another, in case the window
/// never delivered the first and the glide would otherwise wait on it forever.
const LOST: Duration = Duration::from_millis(250);

// Mouse wheel momentum constants.
// GPUI Linux already multiplies discrete wheel notches by SCROLL_LINES (3.0) * line_height (~26px = 78px).
// Adding a constant momentum bonus on tick 1 (~129px total) and scaling with rapid consecutive ticks
// matches typical browser wheel feel.
const WHEEL_BURST_WINDOW: Duration = Duration::from_millis(240);
const WHEEL_MOMENTUM_BASE: f32 = 0.65;
const WHEEL_STREAK_STEP: f32 = 0.35;
const WHEEL_MAX_STREAK: u32 = 5;
const HORIZONTAL_WHEEL_GAIN: f32 = 1.15;

/// Computes the total pixel step for a discrete mouse-wheel notch given the platform's base
/// step (e.g. `3 * line_height`), consecutive same-direction tick streak (1-based), and axis.
pub fn wheel_momentum_step(base_step: f32, streak: u32, is_horizontal: bool) -> f32 {
    if base_step == 0.0 {
        return 0.0;
    }
    let clamped = streak.clamp(1, WHEEL_MAX_STREAK);
    let bonus_factor = WHEEL_MOMENTUM_BASE * (1.0 + WHEEL_STREAK_STEP * (clamped - 1) as f32);
    let axis_gain = match is_horizontal {
        true => HORIZONTAL_WHEEL_GAIN,
        false => 1.0,
    };
    base_step * (1.0 + bonus_factor * axis_gain)
}

#[derive(Default)]
struct Drift {
    shown: Point<Pixels>,
    target: Point<Pixels>,
    velocity: Point<f32>,
    gliding: bool,
    springing: bool,
    last_wheel_at: Option<Instant>,
    wheel_dir: Point<i8>,
    wheel_streak: u32,
    reduce_motion: bool,
    /// When the frame the glide waits on was requested, while one is outstanding.
    armed: Option<Instant>,
    /// Counts the frames the glide requested, so a late one that was asked for again runs once.
    ticket: u64,
    eased: Option<f32>,
    beat: Option<Instant>,
    /// The offset the glide last wrote or started from. A step or aim that finds the scroll
    /// somewhere else carries the glide along by as much, so a hold that kept content in place
    /// mid-glide is not undone.
    placed: Option<Point<Pixels>>,
}

#[derive(Clone)]
pub struct Glide {
    drift: Rc<RefCell<Drift>>,
    pace: f32,
    spring: Option<SpringConfig>,
    watched: Option<EntityId>,
}

impl Default for Glide {
    fn default() -> Self {
        Self::paced(EASE)
    }
}

impl Glide {
    pub fn paced(pace: f32) -> Self {
        Self {
            drift: Rc::default(),
            pace,
            spring: None,
            watched: None,
        }
    }

    pub fn set_pace(&mut self, pace: f32) {
        self.pace = pace;
    }

    pub fn set_spring(&mut self, spring: SpringConfig) {
        self.spring = Some(spring);
    }

    pub fn watch(&mut self, view: EntityId) {
        self.watched = Some(view);
    }

    pub fn sync(&self, scroll: &impl ScrollPosition) {
        let mut drift = self.drift.borrow_mut();
        if !drift.gliding {
            drift.shown = scroll.offset();
            drift.velocity = Point::default();
        }
    }

    /// Updates the cached `reduce_motion` preference so scroll gestures and active animations
    /// immediately respect it.
    pub fn set_reduce_motion(&self, reduce_motion: bool) {
        let mut drift = self.drift.borrow_mut();
        drift.reduce_motion = reduce_motion;
        if reduce_motion {
            drift.gliding = false;
            drift.springing = false;
            drift.velocity = Point::default();
            drift.beat = None;
            drift.eased = None;
        }
    }

    /// Asks again for a frame a glide under way has waited on for longer than `LOST`. A render
    /// calls it, so a glide whose frame went missing carries on without new input.
    pub fn revive(&self, scroll: &impl ScrollPosition, window: &mut Window) {
        if self.drift.borrow().gliding {
            self.schedule_frame(scroll, window);
        }
    }

    /// Handles a discrete mouse-wheel step along `axis` (or both axes when `None`), adding
    /// streak-scaled momentum unless `reduce_motion` is active.
    pub fn nudge_axis(
        &self,
        scroll: &impl ScrollPosition,
        axis: Option<Axis>,
        reduce_motion: bool,
        window: &mut Window,
    ) {
        let needs_frame = {
            let mut drift = self.drift.borrow_mut();
            drift.reduce_motion = reduce_motion;

            let now = Instant::now();
            let landed = scroll.offset();
            let raw_step = landed - drift.shown;
            let raw_x = if axis == Some(Axis::Vertical) {
                0.0
            } else {
                raw_step.x.as_f32()
            };
            let raw_y = if axis == Some(Axis::Horizontal) {
                0.0
            } else {
                raw_step.y.as_f32()
            };
            if raw_x == 0.0 && raw_y == 0.0 {
                return;
            }

            let dir_x = if raw_x > 0.0 {
                1
            } else if raw_x < 0.0 {
                -1
            } else {
                0
            };
            let dir_y = if raw_y > 0.0 {
                1
            } else if raw_y < 0.0 {
                -1
            } else {
                0
            };
            let dir = point(dir_x, dir_y);
            let within_burst = drift
                .last_wheel_at
                .is_some_and(|last| now.duration_since(last) <= WHEEL_BURST_WINDOW);
            if within_burst && dir == drift.wheel_dir {
                drift.wheel_streak = (drift.wheel_streak + 1).min(WHEEL_MAX_STREAK);
            } else {
                drift.wheel_streak = 1;
            }
            drift.wheel_dir = dir;
            drift.last_wheel_at = Some(now);

            let step_x = wheel_momentum_step(raw_x, drift.wheel_streak, true);
            let step_y = wheel_momentum_step(raw_y, drift.wheel_streak, false);
            let boosted_step = point(px(step_x), px(step_y));

            let from = match drift.gliding {
                true => drift.target,
                false => drift.shown,
            };
            let clamped = held(from + boosted_step, scroll);

            if reduce_motion {
                drift.gliding = false;
                drift.springing = false;
                drift.velocity = Point::default();
                drift.beat = None;
                drift.eased = None;
                drift.shown = clamped;
                drift.target = clamped;
                drift.placed = Some(clamped);
                scroll.set_offset(clamped);
                false
            } else {
                drift.target = clamped;
                drift.gliding = (clamped - drift.shown).x.abs() >= REST
                    || (clamped - drift.shown).y.abs() >= REST;
                drift.springing = false;
                drift.velocity = Point::default();
                drift.eased = Some(self.pace);
                drift.placed = Some(drift.shown);
                scroll.set_offset(drift.shown);
                drift.gliding
            }
        };
        if needs_frame {
            self.schedule_frame(scroll, window);
        }
    }

    pub fn nudge(&self, scroll: &impl ScrollPosition, window: &mut Window) {
        let reduce = self.drift.borrow().reduce_motion;
        self.nudge_axis(scroll, None, reduce, window);
    }

    pub fn aim<S: ScrollPosition>(&self, scroll: &S, to: Point<Pixels>, window: &mut Window) {
        if self.drift.borrow().reduce_motion {
            self.jump(scroll, to);
            return;
        }
        {
            let mut drift = self.drift.borrow_mut();
            match drift.gliding {
                true => drift.carry(scroll),
                false => {
                    drift.shown = scroll.offset();
                    drift.placed = Some(drift.shown);
                }
            }
            drift.target = held(to, scroll);
            drift.gliding = true;
            let springing = self.spring.is_some();
            if drift.springing != springing {
                drift.velocity = Point::default();
            }
            drift.springing = springing;
            drift.eased = Some(self.pace);
        }
        self.schedule_frame(scroll, window);
    }

    pub fn jump(&self, scroll: &impl ScrollPosition, to: Point<Pixels>) {
        let landed = {
            let mut drift = self.drift.borrow_mut();
            drift.target = held(to, scroll);
            drift.shown = drift.target;
            drift.gliding = false;
            drift.springing = false;
            drift.velocity = Point::default();
            drift.beat = None;
            drift.eased = None;
            drift.shown
        };
        scroll.set_offset(landed);
    }

    /// Stops a glide under way where the scroll stands now, for input that places the view
    /// itself. Returns whether there was one to stop.
    pub fn stop(&self, scroll: &impl ScrollPosition) -> bool {
        let mut drift = self.drift.borrow_mut();
        if !drift.gliding {
            return false;
        }
        drift.shown = scroll.offset();
        drift.target = drift.shown;
        drift.velocity = Point::default();
        drift.gliding = false;
        drift.springing = false;
        drift.beat = None;
        drift.eased = None;
        true
    }

    /// Whether a glide, the reader's wheel or an aim, is still moving the region.
    pub fn gliding(&self) -> bool {
        self.drift.borrow().gliding
    }

    pub fn goal(&self, scroll: &impl ScrollPosition) -> Point<Pixels> {
        let drift = self.drift.borrow();

        match drift.gliding {
            true => drift.target,
            false => scroll.offset(),
        }
    }

    pub fn presentation(&self, scroll: &impl ScrollPosition) -> Point<Pixels> {
        let drift = self.drift.borrow();

        match drift.gliding && drift.springing {
            true => drift.shown - scroll.offset(),
            false => Point::default(),
        }
    }

    fn schedule_frame(&self, scroll: &impl ScrollPosition, window: &mut Window) {
        let ticket = {
            let mut drift = self.drift.borrow_mut();
            let now = Instant::now();
            if drift
                .armed
                .is_some_and(|asked| now.duration_since(asked) < LOST)
            {
                return;
            }
            drift.armed = Some(now);
            drift.ticket = drift.ticket.wrapping_add(1);
            drift.ticket
        };

        let glide = self.clone();
        let scroll = scroll.clone();
        window.on_next_frame(move |window, cx| glide.step(ticket, &scroll, window, cx));
    }

    fn step<S: ScrollPosition>(&self, ticket: u64, scroll: &S, window: &mut Window, cx: &mut App) {
        let reduce_motion = cx.reduce_motion();
        let landed = {
            let mut drift = self.drift.borrow_mut();
            if drift.ticket != ticket {
                return;
            }
            drift.armed = None;
            drift.reduce_motion = reduce_motion;
            if !drift.gliding {
                return;
            }
            if reduce_motion {
                let target = held(drift.target, scroll);
                drift.shown = target;
                drift.gliding = false;
                drift.springing = false;
                drift.velocity = Point::default();
                drift.beat = None;
                drift.eased = None;
                target
            } else {
                drift.carry(scroll);

                let now = Instant::now();
                let elapsed = drift
                    .beat
                    .replace(now)
                    .map(|beat| now.duration_since(beat).min(STALL))
                    .unwrap_or_else(|| Duration::from_secs_f32(1. / HERTZ));
                let springing = drift.springing;
                let target = match springing {
                    true => landing(drift.target, scroll, window),
                    false => held(drift.target, scroll),
                };
                let settled = if springing {
                    let spring = self.spring.expect("a springing glide has a spring");
                    let x = spring.step(
                        SpringState {
                            position: drift.shown.x.as_f32(),
                            velocity: drift.velocity.x,
                        },
                        target.x.as_f32(),
                        elapsed.as_secs_f32(),
                    );
                    let y = spring.step(
                        SpringState {
                            position: drift.shown.y.as_f32(),
                            velocity: drift.velocity.y,
                        },
                        target.y.as_f32(),
                        elapsed.as_secs_f32(),
                    );
                    drift.shown = point(px(x.position), px(y.position));
                    drift.velocity = point(x.velocity, y.velocity);
                    spring.is_settled(x, target.x.as_f32(), SPRING_REST.as_f32())
                        && spring.is_settled(y, target.y.as_f32(), SPRING_REST.as_f32())
                } else {
                    let pace = drift.eased.unwrap_or(EASE);
                    let ease = 1. - (1. - pace).powf(elapsed.as_secs_f32() * HERTZ);
                    let step = target - drift.shown;
                    drift.shown += point(step.x * ease, step.y * ease);
                    step.x.abs() < REST && step.y.abs() < REST
                };
                match settled {
                    true => {
                        drift.shown = target;
                        drift.gliding = false;
                        drift.springing = false;
                        drift.velocity = Point::default();
                        drift.beat = None;
                        drift.eased = None;
                        target
                    }
                    // layout walks the pixel grid
                    false => match springing {
                        true => grid(held(drift.shown, scroll), window),
                        false => held(drift.shown, scroll),
                    },
                }
            }
        };

        scroll.set_offset(landed);
        self.drift.borrow_mut().placed = Some(landed);
        match self.watched {
            Some(view) => {
                mark_scrolling(cx);
                cx.notify(view);
            }
            None => window.refresh(),
        }
        // A glide that has landed asks for no frame, since the next would find nothing to do.
        if self.drift.borrow().gliding {
            self.schedule_frame(scroll, window);
        }
    }
}

impl Drift {
    /// Carries the glide along by as far as something else moved the scroll since the glide last
    /// wrote it, and takes the scroll where it is now as the glide's own.
    fn carry<S: ScrollPosition>(&mut self, scroll: &S) {
        if !S::EXACT {
            return;
        }
        let Some(placed) = self.placed else {
            return;
        };
        let now = scroll.offset();
        let moved = now - placed;
        self.shown += moved;
        self.target += moved;
        self.placed = Some(now);
    }
}

/// Set while the notifies of a scroll are being delivered.
#[derive(Default)]
struct Scrolling(bool);

impl Global for Scrolling {}

/// Tells observers that the notifies about to be delivered are the work of a scroll. The mark
/// lasts until the effects queued so far have been delivered, so a later change of the view is
/// never taken for scrolling.
pub(crate) fn mark_scrolling(cx: &mut App) {
    let marked = &mut cx.default_global::<Scrolling>().0;
    if mem::replace(marked, true) {
        return;
    }
    cx.defer(|cx| cx.defer(|cx| cx.global_mut::<Scrolling>().0 = false));
}

/// Whether the notify an observer is handling was caused by a scroll. An observer of a scrolled
/// view that only cares about the view's own state can leave such a notify alone.
pub fn scrolling(cx: &App) -> bool {
    cx.try_global::<Scrolling>()
        .is_some_and(|scrolling| scrolling.0)
}

fn grid(at: Point<Pixels>, window: &Window) -> Point<Pixels> {
    point(snapped(at.x, window), snapped(at.y, window))
}

/// Where a spring heading for `at` comes to rest: the nearest whole device pixel the scroll can
/// reach. The offset a spring leaves behind is drawn rounded, so a rest between pixels would jump
/// to one on the frame the spring lets go.
fn landing(at: Point<Pixels>, scroll: &impl ScrollPosition, window: &Window) -> Point<Pixels> {
    let (at, reach, scale) = (held(at, scroll), scroll.max_offset(), window.scale_factor());
    point(
        pixel_within(at.x, reach.x, scale),
        pixel_within(at.y, reach.y, scale),
    )
}

/// The whole device pixel nearest an offset that already lies between `-reach` and zero, rounded
/// inward when the nearest one lies past `-reach`.
fn pixel_within(offset: Pixels, reach: Pixels, scale: f32) -> Pixels {
    let device = offset.as_f32() * scale;
    let nearest = device.round();
    let pixel = match nearest < -reach.max(Pixels::ZERO).as_f32() * scale {
        true => device.ceil(),
        false => nearest,
    };
    px(pixel / scale)
}

fn held(at: Point<Pixels>, scroll: &impl ScrollPosition) -> Point<Pixels> {
    let reach = scroll.max_offset();

    point(
        at.x.clamp(-reach.x.max(Pixels::ZERO), Pixels::ZERO),
        at.y.clamp(-reach.y.max(Pixels::ZERO), Pixels::ZERO),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spring_rests_on_the_nearest_device_pixel_it_can_reach() {
        // -70.8 lies on -88.5 device pixels at a scale of 1.25
        assert_eq!(pixel_within(px(-70.8), px(500.), 1.25), px(-71.2));
        assert_eq!(pixel_within(px(-70.4), px(500.), 1.25), px(-70.4));
        assert_eq!(pixel_within(px(-10.6), px(10.6), 1.), px(-10.));
        assert_eq!(pixel_within(px(0.), px(0.), 2.), px(0.));
    }

    #[test]
    fn wheel_momentum_scales_with_streak_and_caps() {
        let s1 = wheel_momentum_step(-78.0, 1, false);
        let s2 = wheel_momentum_step(-78.0, 2, false);
        let s5 = wheel_momentum_step(-78.0, 5, false);
        let s9 = wheel_momentum_step(-78.0, 9, false);
        assert!(s1 < -78.0);
        assert!(s2 < s1);
        assert!(s5 < s2);
        assert!((s5 - s9).abs() < 1e-4);
        assert!(wheel_momentum_step(-78.0, 1, true) < s1);
    }
}
