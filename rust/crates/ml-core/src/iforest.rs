//! Isolation Forest (Liu et al., 2008), implemented from scratch.
use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};

#[derive(Debug, Clone)]
enum Node {
    Leaf {
        size: usize,
    },
    Split {
        feature: usize,
        value: f64,
        left: Box<Node>,
        right: Box<Node>,
    },
}

#[derive(Debug, Clone)]
pub struct IsolationForest {
    trees: Vec<Node>,
    sample_size: usize,
}

/// Average path length of an unsuccessful BST search over `n` points.
fn c_factor(n: usize) -> f64 {
    match n {
        0 | 1 => 0.0,
        2 => 1.0,
        _ => {
            let n = n as f64;
            2.0 * ((n - 1.0).ln() + 0.577_215_664_9) - 2.0 * (n - 1.0) / n
        }
    }
}

fn build(data: &[&Vec<f64>], depth: usize, max_depth: usize, rng: &mut StdRng) -> Node {
    if data.len() <= 1 || depth >= max_depth {
        return Node::Leaf { size: data.len() };
    }
    let dims = data[0].len();
    // try a few features to find one with spread
    for _ in 0..dims.max(4) {
        let f = rng.gen_range(0..dims);
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for p in data {
            lo = lo.min(p[f]);
            hi = hi.max(p[f]);
        }
        if hi - lo > 1e-12 {
            let v = rng.gen_range(lo..hi);
            let (l, r): (Vec<&Vec<f64>>, Vec<&Vec<f64>>) = data.iter().partition(|p| p[f] < v);
            return Node::Split {
                feature: f,
                value: v,
                left: Box::new(build(&l, depth + 1, max_depth, rng)),
                right: Box::new(build(&r, depth + 1, max_depth, rng)),
            };
        }
    }
    Node::Leaf { size: data.len() }
}

fn path_length(node: &Node, x: &[f64], depth: usize) -> f64 {
    match node {
        Node::Leaf { size } => depth as f64 + c_factor(*size),
        Node::Split {
            feature,
            value,
            left,
            right,
        } => {
            if x[*feature] < *value {
                path_length(left, x, depth + 1)
            } else {
                path_length(right, x, depth + 1)
            }
        }
    }
}

impl IsolationForest {
    pub fn fit(data: &[Vec<f64>], n_trees: usize, sample_size: usize, seed: u64) -> Self {
        assert!(!data.is_empty(), "cannot fit on empty data");
        let mut rng = StdRng::seed_from_u64(seed);
        let psi = sample_size.min(data.len()).max(2);
        let max_depth = (psi as f64).log2().ceil() as usize;
        let mut trees = Vec::with_capacity(n_trees);
        for _ in 0..n_trees {
            let mut sample: Vec<&Vec<f64>> = Vec::with_capacity(psi);
            for _ in 0..psi {
                sample.push(&data[rng.gen_range(0..data.len())]);
            }
            trees.push(build(&sample, 0, max_depth, &mut rng));
        }
        Self {
            trees,
            sample_size: psi,
        }
    }

    /// Anomaly score in (0, 1]; ~0.5 is "normal", → 1 is anomalous.
    pub fn score(&self, x: &[f64]) -> f64 {
        let avg: f64 =
            self.trees.iter().map(|t| path_length(t, x, 0)).sum::<f64>() / self.trees.len() as f64;
        2f64.powf(-avg / c_factor(self.sample_size).max(1e-9))
    }

    pub fn n_trees(&self) -> usize {
        self.trees.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cluster(n: usize, seed: u64) -> Vec<Vec<f64>> {
        let mut r = StdRng::seed_from_u64(seed);
        (0..n)
            .map(|_| vec![r.gen_range(-1.0..1.0), r.gen_range(-1.0..1.0)])
            .collect()
    }

    #[test]
    fn outlier_scores_higher_than_inlier() {
        let data = cluster(200, 1);
        let f = IsolationForest::fit(&data, 100, 64, 42);
        let inlier = f.score(&[0.0, 0.0]);
        let outlier = f.score(&[8.0, 8.0]);
        assert!(outlier > inlier + 0.1, "outlier={outlier} inlier={inlier}");
        assert!(outlier > 0.6);
        assert!(inlier < 0.55);
    }

    #[test]
    fn deterministic_for_seed() {
        let data = cluster(100, 2);
        let a = IsolationForest::fit(&data, 20, 32, 7).score(&[3.0, 3.0]);
        let b = IsolationForest::fit(&data, 20, 32, 7).score(&[3.0, 3.0]);
        assert_eq!(a, b);
    }

    #[test]
    fn handles_constant_data() {
        let data = vec![vec![1.0, 1.0]; 10];
        let f = IsolationForest::fit(&data, 5, 8, 0);
        let s = f.score(&[1.0, 1.0]);
        assert!(s.is_finite() && s > 0.0 && s <= 1.0);
        assert_eq!(f.n_trees(), 5);
    }

    #[test]
    fn c_factor_values() {
        assert_eq!(c_factor(1), 0.0);
        assert_eq!(c_factor(2), 1.0);
        assert!((c_factor(256) - 10.24).abs() < 0.1);
    }

    #[test]
    #[should_panic]
    fn empty_fit_panics() {
        IsolationForest::fit(&[], 1, 1, 0);
    }
}
