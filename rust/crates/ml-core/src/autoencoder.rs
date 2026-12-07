//! A small fully-connected autoencoder trained with SGD (no external ML crates).
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};

#[derive(Debug, Clone)]
struct Dense {
    n_in: usize,
    n_out: usize,
    w: Vec<f64>, // n_out * n_in
    b: Vec<f64>,
    tanh: bool,
}

impl Dense {
    fn new(n_in: usize, n_out: usize, tanh: bool, rng: &mut StdRng) -> Self {
        let lim = (6.0 / (n_in + n_out) as f64).sqrt(); // Xavier
        let w = (0..n_in * n_out)
            .map(|_| rng.gen_range(-lim..lim))
            .collect();
        Self {
            n_in,
            n_out,
            w,
            b: vec![0.0; n_out],
            tanh,
        }
    }

    fn forward(&self, x: &[f64]) -> Vec<f64> {
        (0..self.n_out)
            .map(|o| {
                let z = self.b[o]
                    + (0..self.n_in)
                        .map(|i| self.w[o * self.n_in + i] * x[i])
                        .sum::<f64>();
                if self.tanh {
                    z.tanh()
                } else {
                    z
                }
            })
            .collect()
    }
}

#[derive(Debug, Clone)]
pub struct Autoencoder {
    layers: Vec<Dense>,
}

impl Autoencoder {
    /// `dims` e.g. `[8, 4, 2, 4, 8]`; hidden layers use tanh, output is linear.
    pub fn new(dims: &[usize], seed: u64) -> Self {
        assert!(
            dims.len() >= 3 && dims.first() == dims.last(),
            "symmetric dims required"
        );
        let mut rng = StdRng::seed_from_u64(seed);
        let n = dims.len() - 1;
        let layers = (0..n)
            .map(|i| Dense::new(dims[i], dims[i + 1], i + 1 < n, &mut rng))
            .collect();
        Self { layers }
    }

    pub fn reconstruct(&self, x: &[f64]) -> Vec<f64> {
        self.layers.iter().fold(x.to_vec(), |a, l| l.forward(&a))
    }

    /// Mean squared reconstruction error.
    pub fn error(&self, x: &[f64]) -> f64 {
        let r = self.reconstruct(x);
        x.iter().zip(&r).map(|(a, b)| (a - b).powi(2)).sum::<f64>() / x.len() as f64
    }

    /// One SGD step on a single sample; returns the sample's loss before the update.
    #[allow(clippy::needless_range_loop)] // index-heavy numeric kernel; indices mirror the math
    fn step(&mut self, x: &[f64], lr: f64) -> f64 {
        let mut acts: Vec<Vec<f64>> = vec![x.to_vec()];
        for l in &self.layers {
            let next = l.forward(acts.last().unwrap());
            acts.push(next);
        }
        let out = acts.last().unwrap();
        let n = x.len() as f64;
        let loss = x.iter().zip(out).map(|(a, b)| (a - b).powi(2)).sum::<f64>() / n;
        let mut delta: Vec<f64> = out.iter().zip(x).map(|(o, t)| 2.0 * (o - t) / n).collect();
        for li in (0..self.layers.len()).rev() {
            let a_out = &acts[li + 1];
            let a_in = &acts[li];
            if self.layers[li].tanh {
                for (d, a) in delta.iter_mut().zip(a_out) {
                    *d *= 1.0 - a * a;
                }
            }
            let (n_in, n_out) = (self.layers[li].n_in, self.layers[li].n_out);
            let mut prev = vec![0.0; n_in];
            for o in 0..n_out {
                for i in 0..n_in {
                    prev[i] += self.layers[li].w[o * n_in + i] * delta[o];
                    self.layers[li].w[o * n_in + i] -= lr * delta[o] * a_in[i];
                }
                self.layers[li].b[o] -= lr * delta[o];
            }
            delta = prev;
        }
        loss
    }

    /// Train for `epochs` over `data` (shuffled each epoch). Returns the final mean epoch loss.
    pub fn train(&mut self, data: &[Vec<f64>], epochs: usize, lr: f64, seed: u64) -> f64 {
        if data.is_empty() {
            return 0.0;
        }
        let mut rng = StdRng::seed_from_u64(seed);
        let mut idx: Vec<usize> = (0..data.len()).collect();
        let mut last = 0.0;
        for _ in 0..epochs {
            for i in (1..idx.len()).rev() {
                idx.swap(i, rng.gen_range(0..=i));
            }
            last = idx.iter().map(|&i| self.step(&data[i], lr)).sum::<f64>() / data.len() as f64;
        }
        last
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Data on a 1-D manifold embedded in 4-D.
    fn manifold(n: usize) -> Vec<Vec<f64>> {
        let mut r = StdRng::seed_from_u64(3);
        (0..n)
            .map(|_| {
                let t: f64 = r.gen_range(-1.0..1.0);
                vec![t, 0.5 * t, -t, 0.25 * t]
            })
            .collect()
    }

    #[test]
    fn training_reduces_loss() {
        let data = manifold(100);
        let mut ae = Autoencoder::new(&[4, 3, 1, 3, 4], 1);
        let before: f64 = data.iter().map(|x| ae.error(x)).sum::<f64>() / 100.0;
        ae.train(&data, 150, 0.05, 2);
        let after: f64 = data.iter().map(|x| ae.error(x)).sum::<f64>() / 100.0;
        assert!(after < before * 0.2, "before={before} after={after}");
    }

    #[test]
    fn off_manifold_has_higher_error() {
        let data = manifold(100);
        let mut ae = Autoencoder::new(&[4, 3, 1, 3, 4], 1);
        ae.train(&data, 200, 0.05, 2);
        let on = ae.error(&[0.5, 0.25, -0.5, 0.125]);
        let off = ae.error(&[0.5, -0.9, 0.7, 0.9]);
        assert!(off > on * 5.0, "on={on} off={off}");
    }

    #[test]
    fn output_shape_and_empty_train() {
        let mut ae = Autoencoder::new(&[3, 2, 3], 0);
        assert_eq!(ae.reconstruct(&[1.0, 2.0, 3.0]).len(), 3);
        assert_eq!(ae.train(&[], 10, 0.1, 0), 0.0);
    }

    #[test]
    #[should_panic]
    fn asymmetric_dims_rejected() {
        Autoencoder::new(&[4, 2, 3], 0);
    }
}
