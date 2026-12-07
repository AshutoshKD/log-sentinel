//! Exponentially weighted moving mean/variance with z-score output.
#[derive(Debug, Clone)]
pub struct Ewma {
    alpha: f64,
    mean: f64,
    var: f64,
    min_std: f64,
}

impl Ewma {
    pub fn new(alpha: f64, mean: f64, var: f64, min_std: f64) -> Self {
        assert!((0.0..=1.0).contains(&alpha));
        Self {
            alpha,
            mean,
            var,
            min_std,
        }
    }

    pub fn mean(&self) -> f64 {
        self.mean
    }

    pub fn std(&self) -> f64 {
        self.var.sqrt().max(self.min_std)
    }

    /// z-score of `x` against the state *before* observing it.
    pub fn z(&self, x: f64) -> f64 {
        (x - self.mean) / self.std()
    }

    pub fn update(&mut self, x: f64) {
        let d = x - self.mean;
        self.mean += self.alpha * d;
        self.var = (1.0 - self.alpha) * (self.var + self.alpha * d * d);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn z_and_update() {
        let mut e = Ewma::new(0.5, 10.0, 4.0, 0.1);
        assert!((e.z(14.0) - 2.0).abs() < 1e-9);
        e.update(14.0);
        assert!((e.mean() - 12.0).abs() < 1e-9);
    }

    #[test]
    fn min_std_floor() {
        let e = Ewma::new(0.1, 0.0, 0.0, 0.5);
        assert_eq!(e.std(), 0.5);
        assert_eq!(e.z(1.0), 2.0);
    }

    #[test]
    fn converges_to_constant() {
        let mut e = Ewma::new(0.3, 0.0, 1.0, 0.01);
        for _ in 0..200 {
            e.update(5.0);
        }
        assert!((e.mean() - 5.0).abs() < 1e-6);
        assert!(e.std() <= 0.011);
    }

    #[test]
    #[should_panic]
    fn bad_alpha() {
        Ewma::new(1.5, 0.0, 0.0, 0.1);
    }
}
