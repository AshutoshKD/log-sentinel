//! Ensemble detector: Isolation Forest + autoencoder + per-feature EWMA z-scores.
//!
//! Lifecycle: collects `warmup_windows` feature vectors, then fits scalers and models and calibrates
//! thresholds from the training scores. Afterwards every window is scored; each component is turned
//! into a *ratio to its threshold* (>= 1 means "this model alone calls it anomalous") and the
//! ensemble score is their weighted mean.
use crate::autoencoder::Autoencoder;
use crate::ewma::Ewma;
use crate::features::{FeatureVec, FEATURE_NAMES, N_FEATURES};
use crate::iforest::IsolationForest;
use serde::Serialize;

#[derive(Debug, Clone)]
pub struct DetectorConfig {
    pub warmup_windows: usize,
    pub n_trees: usize,
    pub sample_size: usize,
    pub ae_dims: Vec<usize>,
    pub ae_epochs: usize,
    pub ae_lr: f64,
    pub ewma_alpha: f64,
    pub z_threshold: f64,
    pub seed: u64,
    /// Ensemble score at/above which a window is flagged.
    pub flag_threshold: f64,
}

impl Default for DetectorConfig {
    fn default() -> Self {
        Self {
            warmup_windows: 40,
            n_trees: 100,
            sample_size: 64,
            ae_dims: vec![N_FEATURES, 5, 3, 5, N_FEATURES],
            ae_epochs: 300,
            ae_lr: 0.01,
            ewma_alpha: 0.05,
            z_threshold: 5.0,
            seed: 42,
            flag_threshold: 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Low,
    Medium,
    High,
    Critical,
}

impl Severity {
    pub fn from_score(score: f64) -> Self {
        if score < 1.5 {
            Severity::Low
        } else if score < 2.5 {
            Severity::Medium
        } else if score < 4.0 {
            Severity::High
        } else {
            Severity::Critical
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Components {
    pub iforest: f64,
    pub autoencoder: f64,
    pub ewma: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Contribution {
    pub feature: &'static str,
    pub value: f64,
    pub baseline: f64,
    pub z: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct Verdict {
    pub score: f64,
    pub is_anomaly: bool,
    pub severity: Severity,
    pub components: Components,
    /// Top deviating features, largest |z| first.
    pub contributions: Vec<Contribution>,
}

/// Absolute per-feature lower bound for the scale, in feature units (see `FEATURE_NAMES`).
const STD_FLOOR: [f64; N_FEATURES] = [1.0, 0.005, 0.005, 0.5, 0.2, 0.05, 1.0, 2.0];

struct Trained {
    mean: [f64; N_FEATURES],
    std: [f64; N_FEATURES],
    forest: IsolationForest,
    ae: Autoencoder,
    thr_if: f64,
    thr_ae: f64,
    ewma: Vec<Ewma>,
}

pub struct Detector {
    cfg: DetectorConfig,
    buffer: Vec<FeatureVec>,
    model: Option<Trained>,
}

fn quantile(v: &[f64], q: f64) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    s[((s.len() as f64 - 1.0) * q).round() as usize]
}

impl Trained {
    fn standardize(&self, f: &FeatureVec) -> Vec<f64> {
        (0..N_FEATURES)
            .map(|i| ((f[i] - self.mean[i]) / self.std[i]).clamp(-10.0, 10.0))
            .collect()
    }
}

impl Detector {
    pub fn new(cfg: DetectorConfig) -> Self {
        assert!(cfg.warmup_windows >= 8, "need at least 8 warmup windows");
        assert_eq!(cfg.ae_dims.first(), Some(&N_FEATURES));
        Self {
            cfg,
            buffer: Vec::new(),
            model: None,
        }
    }

    pub fn is_trained(&self) -> bool {
        self.model.is_some()
    }

    pub fn warmup_progress(&self) -> (usize, usize) {
        (
            self.buffer.len().min(self.cfg.warmup_windows),
            self.cfg.warmup_windows,
        )
    }

    fn train(&mut self) {
        let n = self.buffer.len() as f64;
        let mut mean = [0.0; N_FEATURES];
        let mut std = [0.0; N_FEATURES];
        for i in 0..N_FEATURES {
            mean[i] = self.buffer.iter().map(|f| f[i]).sum::<f64>() / n;
            let var = self
                .buffer
                .iter()
                .map(|f| (f[i] - mean[i]).powi(2))
                .sum::<f64>()
                / n;
            // floor keeps near-constant features (e.g. new_templates ≈ 0) from exploding z-scores
            std[i] = var.sqrt().max(0.1 * mean[i].abs()).max(STD_FLOOR[i]);
        }
        let std_data: Vec<Vec<f64>> = self
            .buffer
            .iter()
            .map(|f| {
                (0..N_FEATURES)
                    .map(|i| ((f[i] - mean[i]) / std[i]).clamp(-10.0, 10.0))
                    .collect()
            })
            .collect();

        let forest = IsolationForest::fit(
            &std_data,
            self.cfg.n_trees,
            self.cfg.sample_size,
            self.cfg.seed,
        );
        let mut ae = Autoencoder::new(&self.cfg.ae_dims, self.cfg.seed + 1);
        ae.train(
            &std_data,
            self.cfg.ae_epochs,
            self.cfg.ae_lr,
            self.cfg.seed + 2,
        );

        let if_scores: Vec<f64> = std_data.iter().map(|x| forest.score(x)).collect();
        let ae_errs: Vec<f64> = std_data.iter().map(|x| ae.error(x)).collect();
        let thr_if = (quantile(&if_scores, 0.98) * 1.15).max(0.55);
        let thr_ae = (quantile(&ae_errs, 0.98) * 3.0).max(0.3);

        let ewma = (0..N_FEATURES)
            .map(|i| Ewma::new(self.cfg.ewma_alpha, mean[i], std[i] * std[i], std[i] * 0.5))
            .collect();

        self.model = Some(Trained {
            mean,
            std,
            forest,
            ae,
            thr_if,
            thr_ae,
            ewma,
        });
        self.buffer.clear();
    }

    /// Observe a closed window. `None` while warming up (the window that completes warmup also returns `None`).
    pub fn observe(&mut self, f: &FeatureVec) -> Option<Verdict> {
        if self.model.is_none() {
            self.buffer.push(*f);
            if self.buffer.len() >= self.cfg.warmup_windows {
                self.train();
            }
            return None;
        }
        let z_thr = self.cfg.z_threshold;
        let flag = self.cfg.flag_threshold;
        let m = self.model.as_mut().unwrap();
        let x = m.standardize(f);

        let r_if = m.forest.score(&x) / m.thr_if;
        let r_ae = m.ae.error(&x) / m.thr_ae;
        let zs: Vec<f64> = (0..N_FEATURES).map(|i| m.ewma[i].z(f[i])).collect();
        // mean of the two largest |z| : real incidents move several correlated features, while a lone
        // sparse feature (one new template in a window) should not trip the alarm on its own.
        let mut abs_z: Vec<f64> = zs.iter().map(|z| z.abs().min(12.0)).collect();
        abs_z.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
        let r_ewma = (abs_z[0] + abs_z[1]) / 2.0 / z_thr;

        let score = 0.3 * r_if + 0.3 * r_ae + 0.4 * r_ewma;
        let is_anomaly = score >= flag;

        let mut order: Vec<usize> = (0..N_FEATURES).collect();
        order.sort_by(|&a, &b| {
            zs[b]
                .abs()
                .partial_cmp(&zs[a].abs())
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        let contributions = order
            .into_iter()
            .take(3)
            .filter(|&i| zs[i].abs() >= 1.5)
            .map(|i| Contribution {
                feature: FEATURE_NAMES[i],
                value: f[i],
                baseline: m.ewma[i].mean(),
                z: zs[i],
            })
            .collect();

        if !is_anomaly {
            // only learn from windows we believe are healthy
            for (e, &x) in m.ewma.iter_mut().zip(f.iter()) {
                e.update(x);
            }
        }
        Some(Verdict {
            score,
            is_anomaly,
            severity: Severity::from_score(score),
            components: Components {
                iforest: r_if,
                autoencoder: r_ae,
                ewma: r_ewma,
            },
            contributions,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::rngs::StdRng;
    use rand::{Rng, SeedableRng};

    fn normal_vec(r: &mut StdRng) -> FeatureVec {
        [
            100.0 + r.gen_range(-8.0..8.0),
            0.02 + r.gen_range(-0.01..0.01),
            0.03 + r.gen_range(-0.01..0.01),
            8.0 + r.gen_range(-1.0..1.0f64).round(),
            if r.gen_bool(0.05) { 1.0 } else { 0.0 },
            1.8 + r.gen_range(-0.1..0.1),
            40.0 + r.gen_range(-4.0..4.0),
            90.0 + r.gen_range(-8.0..8.0),
        ]
    }

    fn trained(seed: u64) -> (Detector, StdRng) {
        let mut r = StdRng::seed_from_u64(seed);
        let mut d = Detector::new(DetectorConfig::default());
        for _ in 0..40 {
            assert!(d.observe(&normal_vec(&mut r)).is_none());
        }
        (d, r)
    }

    #[test]
    fn warmup_then_trained() {
        let (d, _) = trained(1);
        assert!(d.is_trained());
        assert_eq!(d.warmup_progress().1, 40);
    }

    #[test]
    fn flags_error_spike_and_names_the_feature() {
        let (mut d, mut r) = trained(2);
        let mut v = normal_vec(&mut r);
        v[1] = 0.45;
        let verdict = d.observe(&v).unwrap();
        assert!(verdict.is_anomaly, "{verdict:?}");
        assert_eq!(verdict.contributions[0].feature, "error_rate");
        assert!(verdict.contributions[0].z > 4.0);
    }

    #[test]
    fn flags_traffic_drop_and_latency() {
        let (mut d, mut r) = trained(3);
        let mut drop = normal_vec(&mut r);
        drop[0] = 8.0;
        assert!(d.observe(&drop).unwrap().is_anomaly);
        let mut lat = normal_vec(&mut r);
        lat[6] = 400.0;
        lat[7] = 900.0;
        assert!(d.observe(&lat).unwrap().is_anomaly);
    }

    #[test]
    fn low_false_positive_rate_on_normal_traffic() {
        let (mut d, mut r) = trained(4);
        let mut fp = 0;
        for _ in 0..300 {
            let v = d.observe(&normal_vec(&mut r)).unwrap();
            if v.is_anomaly {
                eprintln!("FP {:?} {:?}", v.components, v.contributions);
                fp += 1;
            }
        }
        assert!(fp <= 6, "false positives: {fp}/300");
    }

    #[test]
    fn severity_ordering() {
        assert!(Severity::from_score(1.0) < Severity::from_score(2.0));
        assert_eq!(Severity::from_score(5.0), Severity::Critical);
        assert_eq!(Severity::from_score(2.0), Severity::Medium);
    }

    #[test]
    #[should_panic]
    fn tiny_warmup_rejected() {
        Detector::new(DetectorConfig {
            warmup_windows: 2,
            ..Default::default()
        });
    }
}
