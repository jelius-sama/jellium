use std::cell::RefCell;
use std::collections::VecDeque;
use std::mem;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    App, Axis, EntityId, Global, ListState, Pixels, Point, ScrollEvent, ScrollHandle,
    SpringConfig, SpringState, TouchPhase, Window, point, px,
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

// Trackpad kinetic fling constants (analytical exponential friction, frame-rate independent).
const VELOCITY_WINDOW: Duration = Duration::from_millis(110);
const STALE_SAMPLE_AGE: Duration = Duration::from_millis(90);
const MIN_FLING_SPEED: f32 = 90.0;
const MAX_FLING_VELOCITY: f32 = 6000.0;
const FLING_FRICTION_Y: f32 = 2.2;
const FLING_FRICTION_X: f32 = 1.9;
const FLING_BOOST_Y: f32 = 1.15;
const FLING_BOOST_X: f32 = 1.35;

// Classic rubber-band overscroll constants.
const MAX_OVERSCROLL_Y: f32 = 64.0;
const MAX_OVERSCROLL_X: f32 = 56.0;
const OVERSCROLL_RETURN_RATE: f32 = 20.0;
const OVERSCROLL_REST: f32 = 0.4;
const TOUCH_IDLE_TIMEOUT: Duration = Duration::from_millis(65);
const EDGE_TAIL_RATIO: f32 = 0.55;
const EDGE_TAIL_MIN_VISUAL: f32 = 10.0;
const EDGE_TAIL_REGRAB_RATIO: f32 = 0.9;
const EDGE_TAIL_REGRAB_MIN: f32 = 6.0;
const EDGE_FLING_OVERSCROLL: f32 = 0.025;
const EDGE_WHEEL_OVERSCROLL: f32 = 0.25;

/// Pure helper that decides whether an outward overscroll delta is part of a decaying
/// compositor momentum tail rather than a steady or accelerating manual pull.
fn is_decaying_edge_tail(abs_delta: f32, edge_peak: f32, visual_overscroll: f32) -> bool {
    visual_overscroll.abs() >= EDGE_TAIL_MIN_VISUAL
        && edge_peak > EDGE_TAIL_REGRAB_MIN
        && abs_delta < edge_peak * EDGE_TAIL_RATIO
}

/// Classic asymptotic rubber-band curve: slope 1.0 near zero, saturating smoothly at `±max_pull`.
pub fn rubber_band(raw: f32, max_pull: f32) -> f32 {
    if raw == 0.0 || max_pull <= 0.0 {
        return 0.0;
    }
    let abs = raw.abs();
    raw.signum() * (max_pull * abs) / (max_pull + abs)
}

/// Inverse of [`rubber_band`] so catching an overscroll return mid-flight resumes seamlessly.
pub fn invert_rubber_band(visual: f32, max_pull: f32) -> f32 {
    if visual == 0.0 || max_pull <= 0.0 {
        return 0.0;
    }
    let abs = visual.abs().min(max_pull * 0.98);
    visual.signum() * (max_pull * abs) / (max_pull - abs)
}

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

/// Analytically integrates exponential fling deceleration over `dt_secs`, returning
/// `(distance_delta, next_velocity)`. Frame-rate independent.
pub fn fling_decay(velocity: f32, friction: f32, dt_secs: f32) -> (f32, f32) {
    if velocity == 0.0 || friction <= 0.0 || dt_secs <= 0.0 {
        return (0.0, velocity);
    }
    let factor = (-friction * dt_secs).exp();
    let next_v = velocity * factor;
    let dist = (velocity - next_v) / friction;
    (dist, next_v)
}

#[derive(Default)]
struct VelocityTracker {
    samples: VecDeque<(Instant, Point<f32>)>,
}

impl VelocityTracker {
    fn clear(&mut self) {
        self.samples.clear();
    }

    fn push(&mut self, now: Instant, delta: Point<Pixels>) {
        self.samples.push_back((now, point(delta.x.as_f32(), delta.y.as_f32())));
        while let Some((time, _)) = self.samples.front() {
            if now.duration_since(*time) > VELOCITY_WINDOW {
                self.samples.pop_front();
            } else {
                break;
            }
        }
    }

    fn velocity(&self, now: Instant) -> Point<f32> {
        let Some((last_time, _)) = self.samples.back() else {
            return Point::default();
        };
        if now.duration_since(*last_time) > STALE_SAMPLE_AGE {
            return Point::default();
        }
        let Some((first_time, _)) = self.samples.front() else {
            return Point::default();
        };
        let span = last_time.duration_since(*first_time).as_secs_f32();
        if span < 0.004 && self.samples.len() < 2 {
            // Single fast flick frame: assume one 120Hz frame fallback capped safely.
            let sample = self.samples.back().map(|(_, d)| *d).unwrap_or_default();
            return point(
                (sample.x * 60.0).clamp(-MAX_FLING_VELOCITY, MAX_FLING_VELOCITY),
                (sample.y * 60.0).clamp(-MAX_FLING_VELOCITY, MAX_FLING_VELOCITY),
            );
        }
        let dt = span.max(1.0 / 120.0);
        // Weight newer samples more heavily than older ones so deceleration before lift feels natural.
        let mut sum_x = 0.0;
        let mut sum_y = 0.0;
        let mut weight_sum = 0.0;
        let len = self.samples.len().max(1) as f32;
        for (idx, (_, delta)) in self.samples.iter().enumerate() {
            let weight = (idx + 1) as f32 / len;
            sum_x += delta.x * weight;
            sum_y += delta.y * weight;
            weight_sum += weight;
        }
        let scale = if weight_sum > 0.0 {
            (len / weight_sum) / dt
        } else {
            1.0 / dt
        };
        point(
            (sum_x * scale).clamp(-MAX_FLING_VELOCITY, MAX_FLING_VELOCITY),
            (sum_y * scale).clamp(-MAX_FLING_VELOCITY, MAX_FLING_VELOCITY),
        )
    }
}

#[derive(Default)]
struct Drift {
    shown: Point<Pixels>,
    target: Point<Pixels>,
    velocity: Point<f32>,
    gliding: bool,
    springing: bool,
    flinging: bool,
    fling_velocity: Point<f32>,
    overscroll_raw: Point<f32>,
    overscroll_px: Point<f32>,
    overscrolling: bool,
    edge_peak: Point<f32>,
    edge_returning: Point<bool>,
    touch_active: bool,
    last_touch_at: Option<Instant>,
    tracker: VelocityTracker,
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

impl Drift {
    fn overscroll_pixels(&self) -> Point<Pixels> {
        if self.reduce_motion {
            return Point::default();
        }
        point(px(self.overscroll_px.x), px(self.overscroll_px.y))
    }

    fn sync_overscroll_from_raw(&mut self) {
        self.overscroll_px = point(
            rubber_band(self.overscroll_raw.x, MAX_OVERSCROLL_X),
            rubber_band(self.overscroll_raw.y, MAX_OVERSCROLL_Y),
        );
        self.overscrolling =
            self.overscroll_px.x.abs() >= OVERSCROLL_REST
                || self.overscroll_px.y.abs() >= OVERSCROLL_REST;
    }

    fn add_edge_bounce(&mut self, dx: f32, dy: f32) {
        if dx.abs() > 0.1 {
            self.overscroll_px.x =
                (self.overscroll_px.x + dx).clamp(-MAX_OVERSCROLL_X * 0.85, MAX_OVERSCROLL_X * 0.85);
            self.overscroll_raw.x = invert_rubber_band(self.overscroll_px.x, MAX_OVERSCROLL_X);
            self.overscrolling = true;
        }
        if dy.abs() > 0.1 {
            self.overscroll_px.y =
                (self.overscroll_px.y + dy).clamp(-MAX_OVERSCROLL_Y * 0.85, MAX_OVERSCROLL_Y * 0.85);
            self.overscroll_raw.y = invert_rubber_band(self.overscroll_px.y, MAX_OVERSCROLL_Y);
            self.overscrolling = true;
        }
    }

    fn is_animating(&self) -> bool {
        self.gliding || self.flinging || self.overscrolling
    }

    fn stop_motion(&mut self) {
        self.gliding = false;
        self.springing = false;
        self.flinging = false;
        self.fling_velocity = Point::default();
        self.velocity = Point::default();
        self.beat = None;
        self.eased = None;
    }

    fn clear_overscroll(&mut self) {
        self.overscroll_raw = Point::default();
        self.overscroll_px = Point::default();
        self.edge_peak = Point::default();
        self.edge_returning = Point::default();
        self.overscrolling = false;
    }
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
        if !drift.gliding && !drift.flinging {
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
            drift.stop_motion();
            drift.clear_overscroll();
        }
    }

    /// Current visual rubber-band overscroll offset to apply via `layer_translate`.
    pub fn overscroll(&self) -> Point<Pixels> {
        self.drift.borrow().overscroll_pixels()
    }

    /// Asks again for a frame a glide under way has waited on for longer than `LOST`. A render
    /// calls it, so a glide whose frame went missing carries on without new input.
    pub fn revive(&self, scroll: &impl ScrollPosition, window: &mut Window) {
        if self.drift.borrow().is_animating() {
            self.schedule_frame(scroll, window);
        }
    }

    /// Handles a discrete mouse-wheel step along `axis` (or both axes when `None`), adding
    /// streak-scaled momentum and rubber-band bounce at edges unless `reduce_motion` is active.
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
            drift.flinging = false;
            drift.fling_velocity = Point::default();
            drift.touch_active = false;
            drift.tracker.clear();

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
            if within_burst && dir == drift.wheel_dir && (dir_x != 0 || dir_y != 0) {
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
            let wanted = from + boosted_step;
            let clamped = held(wanted, scroll);

            if reduce_motion {
                drift.stop_motion();
                drift.clear_overscroll();
                drift.shown = clamped;
                drift.target = clamped;
                drift.placed = Some(clamped);
                scroll.set_offset(clamped);
                false
            } else {
                let overflow_x = (wanted.x - clamped.x).as_f32();
                let overflow_y = (wanted.y - clamped.y).as_f32();
                let bounce_x = if axis != Some(Axis::Vertical) && overflow_x.abs() > 0.5 {
                    overflow_x * EDGE_WHEEL_OVERSCROLL
                } else {
                    0.0
                };
                let bounce_y = if axis != Some(Axis::Horizontal) && overflow_y.abs() > 0.5 {
                    overflow_y * EDGE_WHEEL_OVERSCROLL
                } else {
                    0.0
                };
                drift.add_edge_bounce(bounce_x, bounce_y);
                drift.target = clamped;
                drift.gliding = (clamped - drift.shown).x.abs() >= REST
                    || (clamped - drift.shown).y.abs() >= REST;
                drift.springing = false;
                drift.velocity = Point::default();
                drift.eased = Some(self.pace);
                drift.placed = Some(drift.shown);
                scroll.set_offset(drift.shown);
                drift.is_animating()
            }
        };
        if needs_frame {
            self.schedule_frame(scroll, window);
        }
    }

    /// Handles a continuous trackpad scroll event along `axis`, providing 1:1 dragging,
    /// classic rubber-band overscroll past either edge, and analytical kinetic fling on lift.
    pub fn handle_precise(
        &self,
        scroll: &impl ScrollPosition,
        event: &ScrollEvent,
        axis: Axis,
        line_height: Pixels,
        reduce_motion: bool,
        window: &mut Window,
    ) {
        let delta = event.delta.pixel_delta(line_height);
        let axis_delta = match axis {
            Axis::Horizontal => delta.x,
            Axis::Vertical => delta.y,
        };
        if axis_delta == Pixels::ZERO
            && !matches!(event.touch_phase, TouchPhase::Ended | TouchPhase::Cancelled)
        {
            return;
        }
        let now = Instant::now();
        let needs_frame = {
            let mut drift = self.drift.borrow_mut();
            drift.reduce_motion = reduce_motion;
            if reduce_motion {
                drift.stop_motion();
                drift.clear_overscroll();
                let clamped = held(scroll.offset(), scroll);
                drift.shown = clamped;
                drift.target = clamped;
                drift.placed = Some(clamped);
                scroll.set_offset(clamped);
                false
            } else {
                match event.touch_phase {
                    TouchPhase::Started => {
                        drift.stop_motion();
                        drift.touch_active = true;
                        drift.last_touch_at = Some(now);
                        drift.edge_peak = Point::default();
                        drift.edge_returning = Point::default();
                        drift.tracker.clear();
                        drift.tracker.push(now, delta);
                        Self::absorb_overscroll(&mut drift, scroll, delta, axis);
                        drift.overscrolling
                    }
                    TouchPhase::Moved => {
                        // Fingers touching back down cancel any ongoing fling immediately.
                        if drift.flinging || drift.gliding {
                            drift.stop_motion();
                        }
                        let new_burst = drift
                            .last_touch_at
                            .is_none_or(|t| now.duration_since(t) > Duration::from_millis(120));
                        if new_burst {
                            drift.edge_peak = Point::default();
                            drift.edge_returning = Point::default();
                        }
                        drift.touch_active = true;
                        drift.last_touch_at = Some(now);
                        if delta.x != Pixels::ZERO || delta.y != Pixels::ZERO {
                            drift.tracker.push(now, delta);
                        }
                        Self::absorb_overscroll(&mut drift, scroll, delta, axis);
                        drift.overscrolling
                    }
                    TouchPhase::Ended | TouchPhase::Cancelled => {
                        drift.touch_active = false;
                        drift.last_touch_at = None;
                        drift.edge_peak = Point::default();
                        drift.edge_returning = Point::default();
                        let release_v = drift.tracker.velocity(now);
                        drift.tracker.clear();
                        let clamped = held(scroll.offset(), scroll);
                        drift.shown = clamped;
                        drift.target = clamped;
                        drift.placed = Some(clamped);
                        scroll.set_offset(clamped);

                        let has_overscroll = drift.overscroll_px.x.abs() >= OVERSCROLL_REST
                            || drift.overscroll_px.y.abs() >= OVERSCROLL_REST;
                        if has_overscroll {
                            drift.overscroll_raw = Point::default();
                            drift.overscrolling = true;
                            drift.beat = Some(now);
                        } else {
                            let (vx, vy) = match axis {
                                Axis::Horizontal => (release_v.x * FLING_BOOST_X, 0.0),
                                Axis::Vertical => (0.0, release_v.y * FLING_BOOST_Y),
                            };
                            let speed = match axis {
                                Axis::Horizontal => vx.abs(),
                                Axis::Vertical => vy.abs(),
                            };
                            if speed >= MIN_FLING_SPEED {
                                drift.fling_velocity = point(vx, vy);
                                drift.flinging = true;
                                drift.beat = Some(now);
                            }
                        }
                        drift.is_animating()
                    }
                }
            }
        };
        if needs_frame {
            self.schedule_frame(scroll, window);
        }
    }

    fn absorb_overscroll(
        drift: &mut Drift,
        scroll: &impl ScrollPosition,
        delta: Point<Pixels>,
        axis: Axis,
    ) {
        let raw = scroll.offset();
        let max = scroll.max_offset();
        match axis {
            Axis::Vertical => {
                let reach = max.y.max(Pixels::ZERO);
                let dy = delta.y.as_f32();
                // Unwind existing rubber-band pull first if the user drags back toward bounds.
                if drift.overscroll_raw.y > 0.0 && dy < 0.0 {
                    drift.edge_peak.y = 0.0;
                    drift.edge_returning.y = false;
                    let next = (drift.overscroll_raw.y + dy).max(0.0);
                    let consumed = next - drift.overscroll_raw.y;
                    drift.overscroll_raw.y = next;
                    let leftover = dy - consumed;
                    let y = px(leftover).clamp(-reach, Pixels::ZERO);
                    scroll.set_offset(point(raw.x, y));
                } else if drift.overscroll_raw.y < 0.0 && dy > 0.0 {
                    drift.edge_peak.y = 0.0;
                    drift.edge_returning.y = false;
                    let next = (drift.overscroll_raw.y + dy).min(0.0);
                    let consumed = next - drift.overscroll_raw.y;
                    drift.overscroll_raw.y = next;
                    let leftover = dy - consumed;
                    let y = (-reach + px(leftover)).clamp(-reach, Pixels::ZERO);
                    scroll.set_offset(point(raw.x, y));
                } else if raw.y > Pixels::ZERO || raw.y < -reach {
                    let excess = if raw.y > Pixels::ZERO {
                        scroll.set_offset(point(raw.x, Pixels::ZERO));
                        raw.y.as_f32()
                    } else {
                        scroll.set_offset(point(raw.x, -reach));
                        (raw.y + reach).as_f32()
                    };
                    let abs_excess = excess.abs();
                    if drift.edge_returning.y {
                        if abs_excess >= drift.edge_peak.y * EDGE_TAIL_REGRAB_RATIO
                            && abs_excess > EDGE_TAIL_REGRAB_MIN
                        {
                            drift.edge_returning.y = false;
                            drift.edge_peak.y = abs_excess;
                            drift.overscroll_raw.y = (drift.overscroll_raw.y + excess)
                                .clamp(-MAX_OVERSCROLL_Y * 2.5, MAX_OVERSCROLL_Y * 2.5);
                            drift.sync_overscroll_from_raw();
                        }
                    } else if is_decaying_edge_tail(
                        abs_excess,
                        drift.edge_peak.y,
                        drift.overscroll_px.y,
                    ) {
                        // Treat a falling-off edge stream as a compositor momentum tail so the
                        // rubber band releases immediately instead of staying pinned.
                        drift.edge_returning.y = true;
                        drift.overscroll_raw.y = 0.0;
                        drift.touch_active = false;
                        drift.last_touch_at = None;
                        drift.overscrolling = drift.overscroll_px.y.abs() >= OVERSCROLL_REST;
                    } else {
                        drift.edge_peak.y = drift.edge_peak.y.max(abs_excess);
                        drift.overscroll_raw.y = (drift.overscroll_raw.y + excess)
                            .clamp(-MAX_OVERSCROLL_Y * 2.5, MAX_OVERSCROLL_Y * 2.5);
                        drift.sync_overscroll_from_raw();
                    }
                } else {
                    drift.edge_peak.y = 0.0;
                    drift.edge_returning.y = false;
                    drift.sync_overscroll_from_raw();
                }
            }
            Axis::Horizontal => {
                let reach = max.x.max(Pixels::ZERO);
                let dx = delta.x.as_f32();
                if drift.overscroll_raw.x > 0.0 && dx < 0.0 {
                    drift.edge_peak.x = 0.0;
                    drift.edge_returning.x = false;
                    let next = (drift.overscroll_raw.x + dx).max(0.0);
                    let consumed = next - drift.overscroll_raw.x;
                    drift.overscroll_raw.x = next;
                    let leftover = dx - consumed;
                    let x = px(leftover).clamp(-reach, Pixels::ZERO);
                    scroll.set_offset(point(x, raw.y));
                } else if drift.overscroll_raw.x < 0.0 && dx > 0.0 {
                    drift.edge_peak.x = 0.0;
                    drift.edge_returning.x = false;
                    let next = (drift.overscroll_raw.x + dx).min(0.0);
                    let consumed = next - drift.overscroll_raw.x;
                    drift.overscroll_raw.x = next;
                    let leftover = dx - consumed;
                    let x = (-reach + px(leftover)).clamp(-reach, Pixels::ZERO);
                    scroll.set_offset(point(x, raw.y));
                } else if raw.x > Pixels::ZERO || raw.x < -reach {
                    let excess = if raw.x > Pixels::ZERO {
                        scroll.set_offset(point(Pixels::ZERO, raw.y));
                        raw.x.as_f32()
                    } else {
                        scroll.set_offset(point(-reach, raw.y));
                        (raw.x + reach).as_f32()
                    };
                    let abs_excess = excess.abs();
                    if drift.edge_returning.x {
                        if abs_excess >= drift.edge_peak.x * EDGE_TAIL_REGRAB_RATIO
                            && abs_excess > EDGE_TAIL_REGRAB_MIN
                        {
                            drift.edge_returning.x = false;
                            drift.edge_peak.x = abs_excess;
                            drift.overscroll_raw.x = (drift.overscroll_raw.x + excess)
                                .clamp(-MAX_OVERSCROLL_X * 2.5, MAX_OVERSCROLL_X * 2.5);
                            drift.sync_overscroll_from_raw();
                        }
                    } else if is_decaying_edge_tail(
                        abs_excess,
                        drift.edge_peak.x,
                        drift.overscroll_px.x,
                    ) {
                        drift.edge_returning.x = true;
                        drift.overscroll_raw.x = 0.0;
                        drift.touch_active = false;
                        drift.last_touch_at = None;
                        drift.overscrolling = drift.overscroll_px.x.abs() >= OVERSCROLL_REST;
                    } else {
                        drift.edge_peak.x = drift.edge_peak.x.max(abs_excess);
                        drift.overscroll_raw.x = (drift.overscroll_raw.x + excess)
                            .clamp(-MAX_OVERSCROLL_X * 2.5, MAX_OVERSCROLL_X * 2.5);
                        drift.sync_overscroll_from_raw();
                    }
                } else {
                    drift.edge_peak.x = 0.0;
                    drift.edge_returning.x = false;
                    drift.sync_overscroll_from_raw();
                }
            }
        }
        drift.shown = held(scroll.offset(), scroll);
        drift.target = drift.shown;
        drift.placed = Some(drift.shown);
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
            drift.flinging = false;
            drift.fling_velocity = Point::default();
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
            drift.stop_motion();
            drift.clear_overscroll();
            drift.target = held(to, scroll);
            drift.shown = drift.target;
            drift.shown
        };
        scroll.set_offset(landed);
    }

    /// Stops a glide or fling under way where the scroll stands now, for input that places the
    /// view itself. Returns whether there was one to stop.
    pub fn stop(&self, scroll: &impl ScrollPosition) -> bool {
        let mut drift = self.drift.borrow_mut();
        if !drift.is_animating() {
            return false;
        }
        drift.stop_motion();
        drift.clear_overscroll();
        drift.shown = held(scroll.offset(), scroll);
        drift.target = drift.shown;
        true
    }

    /// Whether a glide, kinetic fling, or rubber-band return is still running.
    pub fn gliding(&self) -> bool {
        self.drift.borrow().is_animating()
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
        let spring_offset = match drift.gliding && drift.springing {
            true => drift.shown - scroll.offset(),
            false => Point::default(),
        };
        spring_offset + drift.overscroll_pixels()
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
        let (landed, keep_going) = {
            let mut drift = self.drift.borrow_mut();
            if drift.ticket != ticket {
                return;
            }
            drift.armed = None;
            drift.reduce_motion = reduce_motion;
            if reduce_motion {
                let target = held(drift.target, scroll);
                drift.stop_motion();
                drift.clear_overscroll();
                drift.shown = target;
                (Some(target), false)
            } else if !drift.is_animating() {
                return;
            } else {
                drift.carry(scroll);

                let now = Instant::now();
                let elapsed = drift
                    .beat
                    .replace(now)
                    .map(|beat| now.duration_since(beat).min(STALL))
                    .unwrap_or_else(|| Duration::from_secs_f32(1. / HERTZ));
                let dt = elapsed.as_secs_f32();

                let mut next_offset: Option<Point<Pixels>> = None;

                if drift.gliding {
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
                            dt,
                        );
                        let y = spring.step(
                            SpringState {
                                position: drift.shown.y.as_f32(),
                                velocity: drift.velocity.y,
                            },
                            target.y.as_f32(),
                            dt,
                        );
                        drift.shown = point(px(x.position), px(y.position));
                        drift.velocity = point(x.velocity, y.velocity);
                        spring.is_settled(x, target.x.as_f32(), SPRING_REST.as_f32())
                            && spring.is_settled(y, target.y.as_f32(), SPRING_REST.as_f32())
                    } else {
                        let pace = drift.eased.unwrap_or(EASE);
                        let ease = 1. - (1. - pace).powf(dt * HERTZ);
                        let step = target - drift.shown;
                        drift.shown += point(step.x * ease, step.y * ease);
                        step.x.abs() < REST && step.y.abs() < REST
                    };
                    next_offset = Some(match settled {
                        true => {
                            drift.shown = target;
                            drift.gliding = false;
                            drift.springing = false;
                            drift.velocity = Point::default();
                            drift.eased = None;
                            target
                        }
                        false => match springing {
                            true => grid(held(drift.shown, scroll), window),
                            false => held(drift.shown, scroll),
                        },
                    });
                } else if drift.flinging {
                    let (dx, next_vx) = fling_decay(drift.fling_velocity.x, FLING_FRICTION_X, dt);
                    let (dy, next_vy) = fling_decay(drift.fling_velocity.y, FLING_FRICTION_Y, dt);
                    let wanted = drift.shown + point(px(dx), px(dy));
                    let clamped = held(wanted, scroll);
                    let hit_x = (wanted.x - clamped.x).abs() > px(0.1);
                    let hit_y = (wanted.y - clamped.y).abs() > px(0.1);

                    drift.fling_velocity = point(
                        if hit_x { 0.0 } else { next_vx },
                        if hit_y { 0.0 } else { next_vy },
                    );
                    let bounce_x = if hit_x {
                        next_vx * EDGE_FLING_OVERSCROLL
                    } else {
                        0.0
                    };
                    let bounce_y = if hit_y {
                        next_vy * EDGE_FLING_OVERSCROLL
                    } else {
                        0.0
                    };
                    drift.add_edge_bounce(bounce_x, bounce_y);
                    if drift.fling_velocity.x.abs() < 12.0 && drift.fling_velocity.y.abs() < 12.0 {
                        drift.flinging = false;
                        drift.fling_velocity = Point::default();
                    }
                    drift.shown = clamped;
                    drift.target = clamped;
                    next_offset = Some(clamped);
                }

                // Clear touch_active if AxisStop/Ended never arrived for this container so
                // rubber-band overscroll never hangs waiting on a missed end event.
                if drift.touch_active
                    && drift
                        .last_touch_at
                        .is_none_or(|t| now.duration_since(t) >= TOUCH_IDLE_TIMEOUT)
                {
                    drift.touch_active = false;
                    drift.last_touch_at = None;
                    drift.overscroll_raw = Point::default();
                }

                // Smoothly snap visual rubber-band displacement directly back to rest so hard
                // pulls and gentle pulls recover in the exact same crisp duration.
                if drift.overscrolling && !drift.touch_active {
                    let decay = (-OVERSCROLL_RETURN_RATE * dt).exp();
                    drift.overscroll_px.x *= decay;
                    drift.overscroll_px.y *= decay;
                    if drift.overscroll_px.x.abs() < OVERSCROLL_REST {
                        drift.overscroll_px.x = 0.0;
                        drift.edge_peak.x = 0.0;
                        drift.edge_returning.x = false;
                    }
                    if drift.overscroll_px.y.abs() < OVERSCROLL_REST {
                        drift.overscroll_px.y = 0.0;
                        drift.edge_peak.y = 0.0;
                        drift.edge_returning.y = false;
                    }
                    drift.overscroll_raw.x =
                        invert_rubber_band(drift.overscroll_px.x, MAX_OVERSCROLL_X);
                    drift.overscroll_raw.y =
                        invert_rubber_band(drift.overscroll_px.y, MAX_OVERSCROLL_Y);
                    drift.overscrolling =
                        drift.overscroll_px.x != 0.0 || drift.overscroll_px.y != 0.0;
                }

                if !drift.is_animating() {
                    drift.beat = None;
                }
                (next_offset, drift.is_animating())
            }
        };

        if let Some(landed) = landed {
            scroll.set_offset(landed);
            self.drift.borrow_mut().placed = Some(landed);
        }
        match self.watched {
            Some(view) => {
                mark_scrolling(cx);
                cx.notify(view);
            }
            None => window.refresh(),
        }
        if keep_going {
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
    fn rubber_band_is_monotonic_odd_and_bounded() {
        assert_eq!(rubber_band(0.0, 64.0), 0.0);
        let small = rubber_band(10.0, 64.0);
        let large = rubber_band(500.0, 64.0);
        assert!(small > 0.0 && small < 10.0);
        assert!(large > small && large < 64.0);
        assert!((rubber_band(-80.0, 64.0) + rubber_band(80.0, 64.0)).abs() < 1e-4);
        let round_tripped = invert_rubber_band(rubber_band(42.0, 64.0), 64.0);
        assert!((round_tripped - 42.0).abs() < 1e-3);
        let neg_round_tripped = invert_rubber_band(rubber_band(-42.0, 64.0), 64.0);
        assert!((neg_round_tripped + 42.0).abs() < 1e-3);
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

    #[test]
    fn fling_decay_is_framerate_independent() {
        let (d_single, v_single) = fling_decay(1200.0, 3.2, 0.1);
        let mut d_sum = 0.0;
        let mut v = 1200.0;
        for _ in 0..10 {
            let (d, next_v) = fling_decay(v, 3.2, 0.01);
            d_sum += d;
            v = next_v;
        }
        assert!((d_single - d_sum).abs() < 1e-2);
        assert!((v_single - v).abs() < 1e-2);
    }

    #[test]
    fn decaying_edge_tail_triggers_return() {
        assert!(!is_decaying_edge_tail(18.0, 20.0, 24.0));
        assert!(!is_decaying_edge_tail(5.0, 20.0, 4.0));
        assert!(!is_decaying_edge_tail(2.0, 4.0, 24.0));
        assert!(is_decaying_edge_tail(8.0, 24.0, 28.0));
    }

    #[test]
    fn velocity_tracker_ignores_stale_samples() {
        let mut tracker = VelocityTracker::default();
        let t0 = Instant::now();
        tracker.push(t0, point(px(0.0), px(-20.0)));
        tracker.push(t0 + Duration::from_millis(16), point(px(0.0), px(-20.0)));
        let fresh = tracker.velocity(t0 + Duration::from_millis(20));
        assert!(fresh.y < -100.0);
        let stale = tracker.velocity(t0 + Duration::from_millis(200));
        assert_eq!(stale.y, 0.0);
    }
}
