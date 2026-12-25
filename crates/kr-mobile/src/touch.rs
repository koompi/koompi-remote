//! Fingers on the remote screen: where the picture sits in the view, and what
//! touches mean. Written once here, so iOS and Android feel the same and the
//! rules can be tested. The native view only forwards touches and draws with
//! the [`Layout`] it gets back.
//!
//! | Fingers | Touch mode | Trackpad mode |
//! |---|---|---|
//! | Tap | click there | click at the pointer |
//! | Hold, release | right click there | right click at the pointer |
//! | Hold, then drag | drag with the left button | same |
//! | Drag | move the picture if zoomed in, else scroll | move the pointer |
//! | Two-finger tap | right click | right click |
//! | Two-finger drag | scroll | scroll |
//! | Pinch | zoom | zoom |
//!
//! The pad below the picture ([`Viewport::pad`]) always works like trackpad
//! mode, whatever the mode is; there a pinch zooms around the pointer.
//!
//! Scrolling and moving the picture glide on after a flick, as everywhere on a
//! phone, until they slow down or a finger stops them ([`Viewport::coast`]).
//!
//! Without permission to control, fingers only move and zoom the picture, and a
//! tap is reported to the app ([`Layout::taps`]).
//!
//! Lengths are in the view's points (iOS) or dp (Android); times in ms.

use kr_session::{InputEvent, MouseButton};

/// A finger that moved less than this hasn't moved.
const SLOP: f32 = 10.0;
const HOLD_MS: f64 = 450.0;
/// Longest two-finger tap.
const TWO_TAP_MS: f64 = 300.0;
/// A second tap this soon and this close lands on the first one's spot, so the
/// computer sees a double click although fingers are imprecise.
const DOUBLE_MS: f64 = 350.0;
const DOUBLE_SLOP: f32 = 28.0;
const MAX_ZOOM: f32 = 8.0;
/// Remote scroll distance per point of finger travel.
const SCROLL_GAIN: f32 = 1.6;
/// Trackpad: slow movements are precise, fast ones cross the screen.
const POINTER_GAIN: f32 = 1.2;
const POINTER_BOOST: f32 = 0.09;
const POINTER_MAX_GAIN: f32 = 3.2;
/// Trackpad: the picture follows the pointer before it reaches the edge.
const FOLLOW_MARGIN: f32 = 0.18;
/// The computer's own pointer position is adopted after this long without touches.
const ADOPT_MS: f64 = 700.0;
/// A flick's speed is measured over its last moments; a finger that rested
/// before it left doesn't flick.
const FLICK_MS: f64 = 80.0;
const REST_MS: f64 = 40.0;
/// Points per ms: the slowest flick, the fastest, and where gliding ends.
const FLICK_MIN: f32 = 0.15;
const FLICK_MAX: f32 = 6.0;
const COAST_END: f32 = 0.02;
/// Speed left after each ms of gliding. A little less than iOS's own 0.998: the
/// picture answers late, so a long glide would overshoot.
const COAST_KEEP: f64 = 0.997;

/// What a touch did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Down,
    Move,
    Up,
    Cancel,
}

/// How to draw the picture right now.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[repr(C)]
pub struct Layout {
    /// Points per remote pixel.
    pub scale: f32,
    /// Top left corner of the picture in the view.
    pub x: f32,
    pub y: f32,
    /// Pointer to draw, in the view; meaningless unless `pointer_visible`.
    pub pointer_x: f32,
    pub pointer_y: f32,
    pub pointer_visible: bool,
    /// Counts holds: play a haptic when it grows.
    pub holds: u32,
    /// Counts taps that weren't sent to the computer.
    pub taps: u32,
    /// Counts clicks made on the pad: play a light haptic when it grows.
    pub clicks: u32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Finger {
    id: i64,
    x: f32,
    y: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Two {
    Undecided,
    Scroll,
    Zoom,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Gesture {
    Idle,
    /// One finger is down and hasn't moved yet.
    Press {
        x: f32,
        y: f32,
        at: f64,
    },
    /// Held long enough: a right click on release, a drag on movement.
    Held {
        x: f32,
        y: f32,
    },
    /// The left button is down.
    Drag,
    /// One finger moves the pointer, scrolls or moves the picture.
    Slide,
    Pair {
        kind: Two,
        x: f32,
        y: f32,
        spread: f32,
        zoom: f32,
        at: f64,
    },
    /// Nothing more until every finger is up.
    Over,
}

/// Gliding after a flick.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Coast {
    /// Points per ms.
    speed: (f32, f32),
    at: f64,
    /// The picture glides, not the computer's own scrolling.
    picture: bool,
}

pub struct Viewport {
    view: (f32, f32),
    remote: (f32, f32),
    pub trackpad: bool,
    pub control: bool,
    zoom: f32,
    /// Remote point (0…1) in the middle of the view.
    center: (f32, f32),
    /// Remote pointer (0…1) as this side knows it.
    pointer: (f32, f32),
    fingers: Vec<Finger>,
    gesture: Gesture,
    last_tap: Option<(f64, f32, f32, (f32, f32))>,
    last_touch: f64,
    /// The last gesture is, or was, on the pad.
    on_pad: bool,
    /// Latest movements that can end in a flick: time and distance.
    trail: Vec<(f64, f32, f32)>,
    coast: Option<Coast>,
    /// This finger stopped a glide, so it doesn't click.
    stopped: bool,
    holds: u32,
    taps: u32,
    clicks: u32,
}

impl Default for Viewport {
    fn default() -> Self {
        Self {
            view: (0.0, 0.0),
            remote: (0.0, 0.0),
            trackpad: false,
            control: false,
            zoom: 1.0,
            center: (0.5, 0.5),
            pointer: (0.5, 0.5),
            fingers: Vec::new(),
            gesture: Gesture::Idle,
            last_tap: None,
            last_touch: f64::MIN,
            on_pad: false,
            trail: Vec::new(),
            coast: None,
            stopped: false,
            holds: 0,
            taps: 0,
            clicks: 0,
        }
    }
}

impl Viewport {
    /// A new session: whole picture, pointer in the middle. The counters go on,
    /// so the view doesn't take the reset for a tap.
    pub fn reset(&mut self) {
        let (view, holds, taps, clicks) = (self.view, self.holds, self.taps, self.clicks);
        *self = Self { view, holds, taps, clicks, ..Self::default() };
    }

    pub fn set_view(&mut self, width: f32, height: f32) {
        self.view = (width.max(0.0), height.max(0.0));
        self.clamp();
    }

    pub fn set_remote(&mut self, width: u32, height: u32) {
        let remote = (width as f32, height as f32);
        if remote != self.remote {
            // Another display or resolution: show all of it.
            self.remote = remote;
            self.zoom = 1.0;
            self.center = (0.5, 0.5);
        }
    }

    pub fn show_all(&mut self) {
        self.zoom = 1.0;
        self.center = (0.5, 0.5);
    }

    fn ready(&self) -> bool {
        self.view.0 > 0.0 && self.view.1 > 0.0 && self.remote.0 > 0.0 && self.remote.1 > 0.0
    }

    fn scale(&self) -> f32 {
        (self.view.0 / self.remote.0).min(self.view.1 / self.remote.1) * self.zoom
    }

    /// Size of the picture in the view.
    fn size(&self) -> (f32, f32) {
        let scale = self.scale();
        (self.remote.0 * scale, self.remote.1 * scale)
    }

    fn origin(&self) -> (f32, f32) {
        let (w, h) = self.size();
        (self.view.0 / 2.0 - self.center.0 * w, self.view.1 / 2.0 - self.center.1 * h)
    }

    /// No empty border on a side while the other side has picture to show.
    fn clamp(&mut self) {
        if !self.ready() {
            return;
        }
        let (w, h) = self.size();
        let limit = |center: f32, view: f32, size: f32| {
            let half = view / size / 2.0;
            if half >= 0.5 { 0.5 } else { center.clamp(half, 1.0 - half) }
        };
        self.center = (limit(self.center.0, self.view.0, w), limit(self.center.1, self.view.1, h));
    }

    /// Remote point (0…1) under a point of the view; `None` beside the picture.
    fn remote_at(&self, x: f32, y: f32) -> Option<(f32, f32)> {
        let ((ox, oy), (w, h)) = (self.origin(), self.size());
        let p = ((x - ox) / w, (y - oy) / h);
        ((0.0..=1.0).contains(&p.0) && (0.0..=1.0).contains(&p.1)).then_some(p)
    }

    /// Where a remote point (0…1) is in the view.
    fn spot(&self, (x, y): (f32, f32)) -> (f32, f32) {
        let ((ox, oy), (w, h)) = (self.origin(), self.size());
        (ox + x * w, oy + y * h)
    }

    /// Fingers move the pointer instead of touching the picture.
    fn pointing(&self) -> bool {
        self.on_pad || self.trackpad
    }

    fn pan(&mut self, dx: f32, dy: f32) {
        let (w, h) = self.size();
        self.center = (self.center.0 - dx / w, self.center.1 - dy / h);
        self.clamp();
    }

    /// Zoom so that the remote point under (`x`, `y`) stays there.
    fn zoom_at(&mut self, zoom: f32, x: f32, y: f32) {
        let ((ox, oy), (w, h)) = (self.origin(), self.size());
        let fixed = ((x - ox) / w, (y - oy) / h);
        self.zoom = zoom.clamp(1.0, MAX_ZOOM);
        let (w, h) = self.size();
        self.center = (fixed.0 - (x - self.view.0 / 2.0) / w, fixed.1 - (y - self.view.1 / 2.0) / h);
        self.clamp();
    }

    /// Keep the pointer inside the middle of the view.
    fn follow(&mut self) {
        let (w, h) = self.size();
        let limit = |center: f32, pointer: f32, view: f32, size: f32| {
            let reach = view / size * (0.5 - FOLLOW_MARGIN);
            center.clamp(pointer - reach, pointer + reach)
        };
        self.center = (
            limit(self.center.0, self.pointer.0, self.view.0, w),
            limit(self.center.1, self.pointer.1, self.view.1, h),
        );
        self.clamp();
    }

    fn slide_pointer(&mut self, dx: f32, dy: f32) -> InputEvent {
        let (w, h) = self.size();
        let gain = (POINTER_GAIN + dx.hypot(dy) * POINTER_BOOST).min(POINTER_MAX_GAIN);
        self.pointer.0 = (self.pointer.0 + dx * gain / w).clamp(0.0, 1.0);
        self.pointer.1 = (self.pointer.1 + dy * gain / h).clamp(0.0, 1.0);
        self.follow();
        self.moved()
    }

    fn moved(&self) -> InputEvent {
        InputEvent::MouseMove { x: self.pointer.0, y: self.pointer.1 }
    }

    fn button(&self, button: MouseButton, down: bool) -> InputEvent {
        InputEvent::MouseButton { button, down, x: self.pointer.0, y: self.pointer.1 }
    }

    /// Click at a point of the view, or at the pointer in trackpad mode.
    fn click(&mut self, button: MouseButton, x: f32, y: f32) -> Vec<InputEvent> {
        if !self.pointing() {
            match self.remote_at(x, y) {
                Some(p) => self.pointer = p,
                None => return Vec::new(),
            }
        }
        self.click_here(button)
    }

    fn click_here(&mut self, button: MouseButton) -> Vec<InputEvent> {
        self.clicks += u32::from(self.on_pad);
        vec![self.moved(), self.button(button, true), self.button(button, false)]
    }

    fn pair(&self) -> Option<(f32, f32, f32)> {
        let [a, b, ..] = self.fingers.as_slice() else {
            return None;
        };
        Some(((a.x + b.x) / 2.0, (a.y + b.y) / 2.0, (a.x - b.x).hypot(a.y - b.y)))
    }

    /// One finger did something at (`x`, `y`) of the picture's view. Returns the
    /// input to send.
    pub fn touch(&mut self, phase: Phase, id: i64, x: f32, y: f32, now: f64) -> Vec<InputEvent> {
        self.finger(false, phase, id, x, y, now)
    }

    /// The same for the pad. Only its movements matter, not its place.
    pub fn pad(&mut self, phase: Phase, id: i64, x: f32, y: f32, now: f64) -> Vec<InputEvent> {
        self.finger(true, phase, id, x, y, now)
    }

    fn finger(&mut self, on_pad: bool, phase: Phase, id: i64, x: f32, y: f32, now: f64) -> Vec<InputEvent> {
        if !self.ready() || !x.is_finite() || !y.is_finite() {
            return Vec::new();
        }
        if on_pad != self.on_pad && phase != Phase::Cancel {
            // One gesture at a time: a finger on the other surface waits.
            if phase != Phase::Down || !self.fingers.is_empty() {
                return Vec::new();
            }
            self.on_pad = on_pad;
        }
        self.last_touch = now;
        match phase {
            Phase::Down => {
                let glided = self.coast.take().is_some();
                self.trail.clear();
                self.fingers.retain(|f| f.id != id);
                if self.fingers.is_empty() {
                    self.stopped = glided;
                }
                self.fingers.push(Finger { id, x, y });
                self.down(x, y, now);
                Vec::new()
            }
            Phase::Move => {
                let Some(finger) = self.fingers.iter_mut().find(|f| f.id == id) else {
                    return Vec::new();
                };
                let (dx, dy) = (x - finger.x, y - finger.y);
                (finger.x, finger.y) = (x, y);
                self.drag(x, y, dx, dy, now)
            }
            Phase::Up => {
                let events = if self.fingers.iter().any(|f| f.id == id) { self.lift(now) } else { Vec::new() };
                self.fingers.retain(|f| f.id != id);
                if self.fingers.is_empty() {
                    self.gesture = Gesture::Idle;
                }
                events
            }
            Phase::Cancel => self.cancel(),
        }
    }

    /// The system took the touches away, or control ended.
    pub fn cancel(&mut self) -> Vec<InputEvent> {
        self.fingers.clear();
        self.coast = None;
        let held = std::mem::replace(&mut self.gesture, Gesture::Idle) == Gesture::Drag;
        if held { vec![self.button(MouseButton::Left, false)] } else { Vec::new() }
    }

    fn down(&mut self, x: f32, y: f32, now: f64) {
        self.gesture = match (self.fingers.len(), self.gesture) {
            (1, _) => Gesture::Press { x, y, at: now },
            // A second finger during a drag is an accident.
            (_, Gesture::Drag | Gesture::Held { .. }) => self.gesture,
            (2, Gesture::Press { .. } | Gesture::Slide) => match self.pair() {
                Some((x, y, spread)) => Gesture::Pair { kind: Two::Undecided, x, y, spread, zoom: self.zoom, at: now },
                None => Gesture::Over,
            },
            _ => Gesture::Over,
        };
    }

    fn drag(&mut self, x: f32, y: f32, dx: f32, dy: f32, now: f64) -> Vec<InputEvent> {
        match self.gesture {
            Gesture::Press { x: x0, y: y0, .. } if (x - x0).hypot(y - y0) > SLOP => {
                self.gesture = Gesture::Slide;
                Vec::new()
            }
            Gesture::Slide if self.pointing() && self.control => vec![self.slide_pointer(dx, dy)],
            Gesture::Slide => {
                self.trail.push((now, dx, dy));
                if self.zoom > 1.0 || !self.control {
                    self.pan(dx, dy);
                    return Vec::new();
                }
                vec![scroll(dx, dy)]
            }
            Gesture::Held { x: x0, y: y0 } if (x - x0).hypot(y - y0) > SLOP => {
                if !self.pointing() {
                    let Some(start) = self.remote_at(x0, y0) else {
                        self.gesture = Gesture::Over;
                        return Vec::new();
                    };
                    self.pointer = start;
                }
                self.gesture = Gesture::Drag;
                let mut events = vec![self.moved(), self.button(MouseButton::Left, true)];
                events.extend(self.drag(x, y, x - x0, y - y0, now));
                events
            }
            Gesture::Drag if self.pointing() => vec![self.slide_pointer(dx, dy)],
            Gesture::Drag => {
                let ((ox, oy), (w, h)) = (self.origin(), self.size());
                self.pointer = (((x - ox) / w).clamp(0.0, 1.0), ((y - oy) / h).clamp(0.0, 1.0));
                vec![self.moved()]
            }
            Gesture::Pair { kind, x: x0, y: y0, spread, zoom, at } => {
                let Some((x, y, apart)) = self.pair() else {
                    return Vec::new();
                };
                let kind = match kind {
                    Two::Undecided if (apart - spread).abs() > 2.0 * SLOP => Two::Zoom,
                    Two::Undecided if (x - x0).hypot(y - y0) > SLOP => Two::Scroll,
                    other => other,
                };
                match kind {
                    Two::Undecided => return Vec::new(),
                    Two::Zoom => {
                        let (x, y) = if self.on_pad {
                            self.spot(self.pointer)
                        } else {
                            self.pan(x - x0, y - y0);
                            (x, y)
                        };
                        self.zoom_at(zoom * apart / spread.max(1.0), x, y);
                    }
                    Two::Scroll => {
                        self.trail.push((now, x - x0, y - y0));
                        if !self.control {
                            self.pan(x - x0, y - y0);
                        }
                    }
                }
                self.gesture = Gesture::Pair { kind, x, y, spread, zoom, at };
                if kind == Two::Scroll && self.control { vec![scroll(x - x0, y - y0)] } else { Vec::new() }
            }
            _ => Vec::new(),
        }
    }

    fn lift(&mut self, now: f64) -> Vec<InputEvent> {
        let gesture = std::mem::replace(&mut self.gesture, Gesture::Over);
        match gesture {
            Gesture::Press { .. } if self.stopped => Vec::new(),
            Gesture::Press { .. } if !self.control => {
                self.taps += 1;
                Vec::new()
            }
            Gesture::Press { x, y, .. } => {
                let again = self
                    .last_tap
                    .take()
                    .filter(|(at, x0, y0, _)| now - at < DOUBLE_MS && (x - x0).hypot(y - y0) < DOUBLE_SLOP);
                if let Some((.., spot)) = again {
                    self.pointer = spot;
                    return self.click_here(MouseButton::Left);
                }
                let events = self.click(MouseButton::Left, x, y);
                self.last_tap = (!events.is_empty()).then_some((now, x, y, self.pointer));
                events
            }
            Gesture::Held { x, y } => self.click(MouseButton::Right, x, y),
            Gesture::Drag => vec![self.button(MouseButton::Left, false)],
            Gesture::Pair { kind: Two::Undecided, x, y, at, .. } if self.control && now - at < TWO_TAP_MS => {
                self.click(MouseButton::Right, x, y)
            }
            Gesture::Slide => self.flick(self.zoom > 1.0 || !self.control, now),
            Gesture::Pair { kind: Two::Scroll, .. } => self.flick(!self.control, now),
            _ => Vec::new(),
        }
    }

    /// Glide on with the speed of the last moments. Nothing to send yet.
    fn flick(&mut self, picture: bool, now: f64) -> Vec<InputEvent> {
        let trail = std::mem::take(&mut self.trail);
        let recent = || trail.iter().filter(|(at, ..)| now - at < FLICK_MS);
        if let (Some((first, ..)), Some((last, ..))) = (recent().next(), trail.last())
            && now - last < REST_MS
        {
            let (dx, dy) = recent().fold((0.0, 0.0), |(x, y), (_, dx, dy)| (x + dx, y + dy));
            let time = (now - first).max(16.0) as f32;
            let speed = dx.hypot(dy) / time;
            if speed >= FLICK_MIN {
                let k = (FLICK_MAX / speed).min(1.0) / time;
                self.coast = Some(Coast { speed: (dx * k, dy * k), at: now, picture });
            }
        }
        Vec::new()
    }

    /// Once per display refresh, before [`frame`](Self::frame): glide on after a
    /// flick. Returns the input to send.
    pub fn coast(&mut self, now: f64) -> Vec<InputEvent> {
        let Some(Coast { speed: (x, y), at, picture }) = self.coast else {
            return Vec::new();
        };
        let time = now - at;
        if time <= 0.0 {
            return Vec::new();
        }
        let left = COAST_KEEP.powf(time) as f32;
        let travel = (1.0 - left) / -COAST_KEEP.ln() as f32;
        let speed = (x * left, y * left);
        self.coast = (speed.0.hypot(speed.1) > COAST_END).then_some(Coast { speed, at: now, picture });
        if picture {
            self.pan(x * travel, y * travel);
            return Vec::new();
        }
        vec![scroll(x * travel, y * travel)]
    }

    /// Once per display refresh: recognise a hold, adopt the computer's own
    /// pointer (`cursor`, remote pixels, `None` when it is unknown or already
    /// in the picture), and say how to draw.
    pub fn frame(&mut self, cursor: Option<(i32, i32)>, now: f64) -> Layout {
        if !self.ready() {
            return Layout { holds: self.holds, taps: self.taps, clicks: self.clicks, ..Layout::default() };
        }
        if let Gesture::Press { x, y, at } = self.gesture
            && self.control
            && now - at >= HOLD_MS
        {
            self.gesture = Gesture::Held { x, y };
            self.holds += 1;
        }
        let theirs = cursor.map(|(x, y)| (x as f32 / self.remote.0, y as f32 / self.remote.1));
        if let Some(p) = theirs
            && self.fingers.is_empty()
            && now - self.last_touch > ADOPT_MS
        {
            self.pointer = p;
        }
        let (x, y) = self.origin();
        // The trackpad's pointer is drawn where the finger put it, without
        // waiting for the network.
        let shown = if self.pointing() && self.control { self.pointer } else { theirs.unwrap_or_default() };
        let (pointer_x, pointer_y) = self.spot(shown);
        Layout {
            scale: self.scale(),
            x,
            y,
            pointer_x,
            pointer_y,
            pointer_visible: theirs.is_some(),
            holds: self.holds,
            taps: self.taps,
            clicks: self.clicks,
        }
    }
}

/// Content follows the fingers, as everywhere on a phone.
fn scroll(dx: f32, dy: f32) -> InputEvent {
    InputEvent::Wheel { dx: -dx * SCROLL_GAIN, dy: -dy * SCROLL_GAIN }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Phase::*;

    /// A 1600x900 computer in a 400x800 view: 0.25 points per pixel, 400x225 at y 287.5.
    fn phone(trackpad: bool) -> Viewport {
        let mut v = Viewport { trackpad, control: true, ..Viewport::default() };
        v.set_view(400.0, 800.0);
        v.set_remote(1600, 900);
        v
    }

    fn show(events: &[InputEvent]) -> String {
        let one = |e: &InputEvent| match e {
            InputEvent::MouseMove { x, y } => format!("move {x:.2},{y:.2}"),
            InputEvent::MouseButton { button, down, .. } => {
                format!("{}{button:?}", if *down { '+' } else { '-' })
            }
            InputEvent::Wheel { dx, dy } => format!("wheel {dx:.0},{dy:.0}"),
            other => format!("{other:?}"),
        };
        events.iter().map(one).collect::<Vec<_>>().join(" ")
    }

    fn tap(v: &mut Viewport, x: f32, y: f32, now: f64) -> String {
        v.touch(Down, 1, x, y, now);
        show(&v.touch(Up, 1, x, y, now + 60.0))
    }

    #[test]
    fn fits_and_centres() {
        let l = phone(false).frame(None, 0.0);
        assert_eq!((l.scale, l.x, l.y), (0.25, 0.0, 287.5));
        assert!(!l.pointer_visible);
        assert_eq!(Viewport::default().frame(None, 0.0), Layout::default());
    }

    #[test]
    fn tap_clicks_under_the_finger_and_twice_on_one_spot() {
        let mut v = phone(false);
        assert_eq!(tap(&mut v, 200.0, 400.0, 0.0), "move 0.50,0.50 +Left -Left");
        assert_eq!(tap(&mut v, 212.0, 408.0, 150.0), "move 0.50,0.50 +Left -Left", "a double click");
        assert_eq!(tap(&mut v, 212.0, 408.0, 2000.0), "move 0.53,0.54 +Left -Left");
        assert_eq!(tap(&mut v, 200.0, 100.0, 4000.0), "", "beside the picture");
    }

    #[test]
    fn hold_is_a_right_click_or_a_drag() {
        let mut v = phone(false);
        v.touch(Down, 1, 200.0, 400.0, 0.0);
        assert_eq!(v.frame(None, 100.0).holds, 0);
        assert_eq!(v.frame(None, 500.0).holds, 1);
        assert_eq!(show(&v.touch(Up, 1, 201.0, 400.0, 600.0)), "move 0.50,0.50 +Right -Right");

        v.touch(Down, 1, 200.0, 400.0, 1000.0);
        v.frame(None, 1500.0);
        assert_eq!(show(&v.touch(Move, 1, 240.0, 400.0, 1520.0)), "move 0.50,0.50 +Left move 0.60,0.50");
        assert_eq!(show(&v.touch(Move, 1, 900.0, 400.0, 1540.0)), "move 1.00,0.50");
        assert_eq!(show(&v.touch(Up, 1, 900.0, 400.0, 1560.0)), "-Left");
    }

    #[test]
    fn an_interrupted_drag_lets_go() {
        let mut v = phone(false);
        v.touch(Down, 1, 200.0, 400.0, 0.0);
        v.frame(None, 500.0);
        v.touch(Move, 1, 240.0, 400.0, 520.0);
        assert_eq!(show(&v.touch(Cancel, 1, 240.0, 400.0, 540.0)), "-Left");
        assert_eq!(show(&v.cancel()), "");
    }

    #[test]
    fn a_finger_scrolls_until_zoomed_in_then_moves_the_picture() {
        let mut v = phone(false);
        v.touch(Down, 1, 200.0, 400.0, 0.0);
        assert_eq!(show(&v.touch(Move, 1, 200.0, 380.0, 10.0)), "", "the slop isn't scrolled");
        assert_eq!(show(&v.touch(Move, 1, 200.0, 370.0, 20.0)), "wheel -0,16");
        v.touch(Up, 1, 200.0, 370.0, 30.0);

        pinch(&mut v);
        let before = v.frame(None, 200.0);
        assert!((before.scale - 1.0).abs() < 0.01, "{before:?}");
        v.touch(Down, 1, 200.0, 400.0, 300.0);
        v.touch(Move, 1, 180.0, 400.0, 310.0);
        assert_eq!(show(&v.touch(Move, 1, 150.0, 400.0, 320.0)), "");
        assert!((v.frame(None, 330.0).x - (before.x - 30.0)).abs() < 0.1);
    }

    /// Four times larger around the middle of the view.
    fn pinch(v: &mut Viewport) {
        v.touch(Down, 1, 180.0, 400.0, 100.0);
        v.touch(Down, 2, 220.0, 400.0, 100.0);
        for step in 1..=60 {
            v.touch(Move, 1, 180.0 - step as f32, 400.0, 110.0);
            v.touch(Move, 2, 220.0 + step as f32, 400.0, 110.0);
        }
        assert_eq!(show(&v.touch(Up, 1, 120.0, 400.0, 180.0)), "");
        assert_eq!(show(&v.touch(Up, 2, 280.0, 400.0, 190.0)), "");
    }

    #[test]
    fn pinch_keeps_the_spot_and_stays_in_bounds() {
        let mut v = phone(false);
        pinch(&mut v);
        let l = v.frame(None, 200.0);
        assert!((l.x + 600.0).abs() < 3.0 && (l.y + 50.0).abs() < 3.0, "{l:?}");
        // Dragged far away: the picture's edge stops at the view's edge.
        v.touch(Down, 1, 10.0, 400.0, 300.0);
        v.touch(Move, 1, 30.0, 400.0, 310.0);
        v.touch(Move, 1, 9000.0, 400.0, 320.0);
        assert_eq!(v.frame(None, 330.0).x, 0.0);
        v.touch(Up, 1, 9000.0, 400.0, 330.0);
        // A turned phone keeps the zoom and stays in bounds.
        v.set_view(800.0, 400.0);
        let l = v.frame(None, 400.0);
        assert!(l.x <= 0.0 && l.x + 1600.0 * l.scale >= 800.0 - 0.1, "{l:?}");
        v.show_all();
        assert!((v.frame(None, 410.0).scale - 0.444).abs() < 0.001);
    }

    #[test]
    fn two_fingers_scroll_or_right_click() {
        let mut v = phone(false);
        v.touch(Down, 1, 180.0, 400.0, 0.0);
        v.touch(Down, 2, 220.0, 400.0, 10.0);
        assert_eq!(show(&v.touch(Up, 2, 220.0, 400.0, 90.0)), "move 0.50,0.50 +Right -Right");
        assert_eq!(show(&v.touch(Up, 1, 180.0, 400.0, 100.0)), "", "once");

        v.touch(Down, 1, 180.0, 400.0, 1000.0);
        v.touch(Down, 2, 220.0, 400.0, 1000.0);
        let mut total = 0.0;
        for step in 1..=20 {
            let y = 400.0 - step as f32 * 2.0;
            for id in [1, 2] {
                for event in v.touch(Move, id, 160.0 + id as f32 * 20.0, y, 1010.0) {
                    let InputEvent::Wheel { dy, .. } = event else { panic!("{event:?}") };
                    total += dy;
                }
            }
        }
        assert!((40.0..=66.0).contains(&total), "{total}");
    }

    #[test]
    fn trackpad_moves_the_pointer_and_the_picture_follows() {
        let mut v = phone(true);
        assert_eq!(tap(&mut v, 10.0, 10.0, 0.0), "move 0.50,0.50 +Left -Left", "at the pointer");
        v.touch(Down, 1, 100.0, 700.0, 1000.0);
        v.touch(Move, 1, 112.0, 700.0, 1010.0);
        let sent = show(&v.touch(Move, 1, 122.0, 700.0, 1020.0));
        assert!(sent.starts_with("move 0.5") && sent.ends_with(",0.50"), "{sent}");
        v.touch(Up, 1, 122.0, 700.0, 1030.0);

        pinch(&mut v);
        v.touch(Down, 1, 100.0, 700.0, 2000.0);
        for step in 1..=40 {
            v.touch(Move, 1, 100.0 + step as f32 * 12.0, 700.0, 2000.0 + f64::from(step));
        }
        let l = v.frame(Some((0, 0)), 2050.0);
        assert!(l.pointer_visible && (0.0..=400.0).contains(&l.pointer_x), "{l:?}");
        assert!(l.x < -700.0, "the picture moved: {l:?}");
    }

    #[test]
    fn the_pad_moves_the_pointer_in_every_mode() {
        let mut v = phone(false);
        v.pad(Down, 1, 100.0, 50.0, 0.0);
        assert_eq!(show(&v.pad(Up, 1, 100.0, 50.0, 60.0)), "move 0.50,0.50 +Left -Left", "at the pointer");
        assert_eq!(v.frame(None, 70.0).clicks, 1);

        v.pad(Down, 1, 100.0, 50.0, 1000.0);
        v.pad(Move, 1, 112.0, 50.0, 1010.0);
        let sent = show(&v.pad(Move, 1, 132.0, 50.0, 1020.0));
        assert!(sent.starts_with("move 0.6") && sent.ends_with(",0.50"), "{sent}");
        assert_eq!(show(&v.touch(Down, 2, 200.0, 400.0, 1030.0)), "", "a second surface waits");
        assert_eq!(show(&v.touch(Up, 2, 200.0, 400.0, 1040.0)), "");
        assert_eq!(show(&v.pad(Up, 1, 132.0, 50.0, 1050.0)), "");
        let l = v.frame(Some((0, 0)), 1060.0);
        assert!(l.pointer_x > 240.0, "drawn where the finger put it: {l:?}");

        // The picture still takes touches of its own.
        assert_eq!(tap(&mut v, 200.0, 400.0, 3000.0), "move 0.50,0.50 +Left -Left");
        assert_eq!(v.frame(None, 3100.0).clicks, 1, "no haptic for the picture");
    }

    #[test]
    fn a_pinch_on_the_pad_zooms_around_the_pointer() {
        let mut v = phone(false);
        v.frame(Some((1200, 450)), 0.0);
        v.pad(Down, 1, 20.0, 50.0, 1000.0);
        v.pad(Down, 2, 60.0, 50.0, 1000.0);
        for step in 1..=20 {
            v.pad(Move, 1, 20.0 - step as f32, 50.0, 1010.0);
            v.pad(Move, 2, 60.0 + step as f32, 50.0, 1010.0);
        }
        let l = v.frame(Some((1200, 450)), 1020.0);
        assert!((l.scale - 0.5).abs() < 0.01 && (l.pointer_x - 300.0).abs() < 0.5, "{l:?}");
    }

    /// One finger over the picture at 1 point per ms, then off.
    fn flick(v: &mut Viewport, (dx, dy): (f32, f32), rest: f64) {
        let at = |step: i32| (200.0 + dx * step as f32 * 10.0, 400.0 + dy * step as f32 * 10.0);
        v.touch(Down, 1, at(0).0, at(0).1, 0.0);
        for step in 1..=10 {
            v.touch(Move, 1, at(step).0, at(step).1, f64::from(step) * 10.0);
        }
        v.touch(Up, 1, at(10).0, at(10).1, 100.0 + rest);
    }

    #[test]
    fn a_flick_glides_on_until_it_slows_down() {
        let mut v = phone(false);
        flick(&mut v, (0.0, -1.0), 0.0);
        let mut steps = Vec::new();
        for frame in 1..200 {
            for event in v.coast(100.0 + f64::from(frame) * 16.0) {
                let InputEvent::Wheel { dy, .. } = event else { panic!("{event:?}") };
                steps.push(dy);
            }
        }
        assert!(steps.windows(2).all(|w| w[1] < w[0] && w[1] > 0.0), "slower and slower: {steps:?}");
        let total: f32 = steps.iter().sum();
        assert!((400.0..700.0).contains(&total) && steps.len() < 120, "{total} in {} steps", steps.len());

        flick(&mut v, (0.0, -1.0), 200.0);
        assert_eq!(show(&v.coast(320.0)), "", "a finger that rested doesn't flick");
    }

    #[test]
    fn a_touch_stops_the_glide_without_a_click() {
        let mut v = phone(false);
        flick(&mut v, (0.0, -1.0), 0.0);
        assert_ne!(show(&v.coast(116.0)), "");
        assert_eq!(tap(&mut v, 200.0, 400.0, 130.0), "");
        assert_eq!(show(&v.coast(200.0)), "");
        assert_eq!(tap(&mut v, 200.0, 400.0, 1000.0), "move 0.50,0.50 +Left -Left", "the next one clicks");
    }

    #[test]
    fn a_zoomed_picture_glides_and_stays_in_bounds() {
        let mut v = phone(false);
        pinch(&mut v);
        let before = v.frame(None, 200.0).x;
        flick(&mut v, (-1.0, 0.0), 0.0);
        let after = v.frame(None, 100.0).x;
        assert_eq!(show(&v.coast(200.0)), "", "nothing for the computer");
        let gliding = v.frame(None, 200.0).x;
        assert!(gliding < after - 50.0 && after < before, "{before} {after} {gliding}");
        flick(&mut v, (-1.0, 0.0), 0.0);
        flick(&mut v, (-1.0, 0.0), 0.0);
        flick(&mut v, (-1.0, 0.0), 0.0);
        flick(&mut v, (-1.0, 0.0), 0.0);
        v.coast(9000.0);
        let l = v.frame(None, 9000.0);
        assert!((l.x - (400.0 - 1600.0 * l.scale)).abs() < 0.1, "stops at the edge: {l:?}");
    }

    #[test]
    fn the_computers_own_pointer_is_adopted_when_idle() {
        let mut v = phone(true);
        assert_eq!(v.frame(Some((400, 450)), 0.0).pointer_x, 100.0);
        v.touch(Down, 1, 100.0, 700.0, 10.0);
        v.touch(Up, 1, 100.0, 700.0, 40.0);
        assert_eq!(v.frame(Some((1600, 450)), 100.0).pointer_x, 100.0, "not right after a touch");
        assert_eq!(v.frame(Some((1600, 450)), 1000.0).pointer_x, 400.0);
    }

    #[test]
    fn viewing_only_sends_nothing() {
        let mut v = phone(false);
        v.control = false;
        assert_eq!(tap(&mut v, 200.0, 400.0, 0.0), "");
        assert_eq!(v.frame(None, 100.0).taps, 1);
        v.touch(Down, 1, 200.0, 400.0, 200.0);
        assert_eq!(v.frame(None, 900.0).holds, 0);
        v.touch(Move, 1, 200.0, 300.0, 910.0);
        assert_eq!(show(&v.touch(Move, 1, 200.0, 250.0, 920.0)), "");
        v.touch(Up, 1, 200.0, 250.0, 930.0);
        pinch(&mut v);
        assert!(v.frame(None, 1000.0).scale > 0.9);
        v.reset();
        assert_eq!(v.frame(None, 1100.0).taps, 1, "a reset isn't a tap");
    }
}
