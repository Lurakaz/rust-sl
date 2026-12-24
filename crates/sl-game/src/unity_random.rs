//! Process-wide UnityEngine.Random stream, independent of map System.Random.
use rapier3d::prelude::Vector;
use std::{
    sync::{LazyLock, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

static STREAM: LazyLock<Mutex<UnityRandom>> = LazyLock::new(|| {
    let ticks = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    Mutex::new(UnityRandom::seed(ticks as i32))
});

pub(crate) fn initialize() {
    LazyLock::force(&STREAM);
}

// A deterministic round can use the real call chain without interfering
// with concurrently running tests that also generate facilities.
#[cfg(test)]
thread_local! {
    pub(crate) static ROUND_STREAM: std::cell::Cell<Option<&'static Mutex<UnityRandom>>> = const { std::cell::Cell::new(None) };
}

pub(crate) trait Source {
    fn next(&mut self) -> u32;
}
impl Source for [u32; 4] {
    fn next(&mut self) -> u32 {
        let [x, y, z, w] = *self;
        let t = x ^ (x << 11);
        let result = w ^ (w >> 19) ^ t ^ (t >> 8);
        *self = [y, z, w, result];
        result
    }
}
/// The process-wide state, locked for one draw at a time. Whoever holds the
/// stream may call something that draws as well.
pub(crate) struct Shared;
impl Shared {
    fn with<T>(&self, run: impl FnOnce(&mut [u32; 4]) -> T) -> T {
        #[cfg(test)]
        if let Some(stream) = ROUND_STREAM.get() {
            return run(&mut stream.lock().unwrap().0);
        }
        run(&mut STREAM.lock().unwrap_or_else(|e| e.into_inner()).0)
    }
}
impl Source for Shared {
    fn next(&mut self) -> u32 {
        self.with(Source::next)
    }
}

pub(crate) fn stream() -> UnityRandom<Shared> {
    UnityRandom(Shared)
}

pub(crate) struct UnityRandom<S = [u32; 4]>(pub S);
#[cfg(test)]
impl UnityRandom<Shared> {
    pub fn state(&self) -> [u32; 4] {
        self.0.with(|state| *state)
    }
}
impl UnityRandom {
    pub fn seed(seed: i32) -> Self {
        let mut state = [seed as u32; 4];
        for i in 1..4 {
            state[i] = state[i - 1].wrapping_mul(1812433253).wrapping_add(1);
        }
        Self(state)
    }
}
impl<S: Source> UnityRandom<S> {
    fn next(&mut self) -> u32 {
        self.0.next()
    }
    pub fn int(&mut self, min: i32, max: i32) -> i32 {
        match min.cmp(&max) {
            std::cmp::Ordering::Equal => min,
            std::cmp::Ordering::Less => min.wrapping_add_unsigned(self.next() % min.abs_diff(max)),
            std::cmp::Ordering::Greater => {
                min.wrapping_sub_unsigned(self.next() % min.abs_diff(max))
            }
        }
    }
    pub fn index(&mut self, count: usize) -> usize {
        self.int(0, count.try_into().unwrap()) as usize
    }
    pub fn value(&mut self) -> f32 {
        (self.next() & 0x7fffff) as f32 * (1. / 8388607.)
    }
    pub fn float(&mut self, min: f32, max: f32) -> f32 {
        let (min, max) = if min > max { (max, min) } else { (min, max) };
        let t = self.value();
        min * t + max * (1. - t)
    }
    /// Random.onUnitSphere. The order of the draws in these three functions
    /// was read from the UnityPlayer.dll of the dedicated server.
    pub fn on_unit_sphere(&mut self) -> Vector<f32> {
        let z = self.float(-1., 1.);
        let angle = self.float(0., std::f32::consts::TAU);
        let r = (1. - z * z).max(0.).sqrt();
        Vector::new(r * angle.cos(), r * angle.sin(), z)
    }
    /// Random.insideUnitSphere.
    pub fn inside_unit_sphere(&mut self) -> Vector<f32> {
        self.on_unit_sphere() * self.value().powf(1. / 3.)
    }
    /// Random.insideUnitCircle.
    pub fn inside_unit_circle(&mut self) -> [f32; 2] {
        let angle = self.float(0., std::f32::consts::TAU);
        let r = self.float(0., 1.).sqrt();
        [angle.cos() * r, angle.sin() * r]
    }
}

#[test]
fn unit_shapes_draw_like_the_native_functions() {
    let mut points = UnityRandom::seed(5);
    let mut values = UnityRandom::seed(5);
    for _ in 0..50 {
        let v = points.inside_unit_sphere();
        let [z, _, radius] = std::array::from_fn(|_| values.value());
        let radius = radius.cbrt();
        assert!((v.norm() - radius).abs() < 1e-5);
        assert!((v.z - (1. - 2. * z) * radius).abs() < 1e-5);
        let [x, y] = points.inside_unit_circle();
        let [_, radius] = std::array::from_fn(|_| values.value());
        assert!((x * x + y * y - (1. - radius)).abs() < 1e-5);
    }
    assert_eq!(points.0, values.0);
}

// Recorded Unity output, sequential draws after InitState(1234).
// https://gist.github.com/macklinb/a00be6b616cbf20fa95e4227575fe50b
#[test]
fn unity_known_answers() {
    assert_eq!(UnityRandom::seed(0).0, [0, 1, 1812433254, 1900727103]);
    let mut rng = UnityRandom::seed(1234);
    for expected in [1315917191, 1348720129, 1305464022, 1278673611, 2021684663] {
        assert_eq!(rng.int(0, i32::MAX), expected);
    }
    assert_eq!(rng.int(0, i32::MIN), -916287344);
    for _ in 6..20 {
        rng.next();
    }
    assert_eq!(rng.int(42, 42), 42);
    assert_eq!(rng.0[3], 3322349983);
    for _ in 0..5 {
        rng.value();
    }
    // The Unity log prints seven significant digits. Compare at that
    // precision without rounding the decimal reference to f32 a second time.
    for expected in ["73.35463", "69.16753", "91.95337", "7.068896", "2.080286"] {
        let actual = rng.float(0., 100.);
        let places = if actual >= 10. { 5 } else { 6 };
        assert_eq!(format!("{actual:.places$}"), expected);
    }
    assert_eq!(
        UnityRandom::seed(7).float(8., -2.),
        UnityRandom::seed(7).float(-2., 8.)
    );
    let mut endpoints = UnityRandom([0, 0, 0, 0]);
    assert_eq!(endpoints.float(-1., 3.), 3.);
    endpoints.0[3] = 0x7ffff0;
    assert_eq!(endpoints.float(-1., 3.), -1.);
}
