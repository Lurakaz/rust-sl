//! Mirror `ExponentialMovingAverage`.

#[derive(Clone, Copy, Debug)]
pub struct ExponentialMovingAverage {
    alpha: f64,
    initialized: bool,
    pub value: f64,
    pub variance: f64,
    pub standard_deviation: f64,
}

impl ExponentialMovingAverage {
    pub fn new(n: i32) -> Self {
        Self { alpha: 2.0 / (n as f64 + 1.0), initialized: false, value: 0.0, variance: 0.0, standard_deviation: 0.0 }
    }

    pub fn add(&mut self, v: f64) {
        if self.initialized {
            let d = v - self.value;
            self.value += self.alpha * d;
            self.variance = (1.0 - self.alpha) * (self.variance + self.alpha * d * d);
            self.standard_deviation = self.variance.sqrt();
        } else {
            self.value = v;
            self.initialized = true;
        }
    }

    pub fn reset(&mut self) {
        self.initialized = false;
        self.value = 0.0;
        self.variance = 0.0;
        self.standard_deviation = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn first_sample_initializes() {
        let mut e = ExponentialMovingAverage::new(6);
        e.add(10.0);
        assert_eq!(e.value, 10.0);
        e.add(17.0);
        assert!((e.value - 12.0).abs() < 1e-9);
    }
}
