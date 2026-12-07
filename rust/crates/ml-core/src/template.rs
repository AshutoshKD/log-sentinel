//! Drain-style online log template mining.
//!
//! Variable tokens (anything containing a digit, long hex ids, ...) are masked to `<*>`.
//! Messages are bucketed by (token count, first token) and merged into the most similar
//! existing cluster when similarity >= `sim_threshold`; differing positions become wildcards.
use serde::Serialize;
use std::collections::HashMap;

pub const WILDCARD: &str = "<*>";

#[derive(Debug, Clone, Serialize)]
pub struct Cluster {
    pub id: u32,
    pub tokens: Vec<String>,
    pub count: u64,
}

impl Cluster {
    pub fn template(&self) -> String {
        self.tokens.join(" ")
    }
}

#[derive(Debug)]
pub struct TemplateMiner {
    clusters: Vec<Cluster>,
    buckets: HashMap<(usize, String), Vec<usize>>,
    sim_threshold: f64,
}

impl Default for TemplateMiner {
    fn default() -> Self {
        Self::new(0.6)
    }
}

/// Mask a single token if it looks like a variable.
pub fn mask_token(tok: &str) -> String {
    if let Some((k, v)) = tok.split_once('=') {
        if !k.is_empty() && is_variable(v) {
            return format!("{k}={WILDCARD}");
        }
    }
    if is_variable(tok) {
        WILDCARD.to_string()
    } else {
        tok.to_string()
    }
}

fn is_variable(tok: &str) -> bool {
    if tok.is_empty() {
        return false;
    }
    if tok.chars().any(|c| c.is_ascii_digit()) {
        return true;
    }
    // long hex-looking identifiers without digits are rare; treat 12+ hex chars as ids
    tok.len() >= 12 && tok.chars().all(|c| c.is_ascii_hexdigit())
}

impl TemplateMiner {
    pub fn new(sim_threshold: f64) -> Self {
        Self {
            clusters: Vec::new(),
            buckets: HashMap::new(),
            sim_threshold,
        }
    }

    pub fn tokenize(msg: &str) -> Vec<String> {
        msg.split_whitespace().map(mask_token).collect()
    }

    /// Add a message. Returns `(cluster_id, is_new_cluster)`.
    pub fn add(&mut self, msg: &str) -> (u32, bool) {
        let mut tokens = Self::tokenize(msg);
        if tokens.is_empty() {
            tokens.push(WILDCARD.to_string());
        }
        let key = (tokens.len(), tokens[0].clone());
        let mut best: Option<(usize, f64)> = None;
        if let Some(cands) = self.buckets.get(&key) {
            for &ci in cands {
                let s = similarity(&self.clusters[ci].tokens, &tokens);
                if best.is_none_or(|(_, bs)| s > bs) {
                    best = Some((ci, s));
                }
            }
        }
        match best {
            Some((ci, s)) if s >= self.sim_threshold => {
                let c = &mut self.clusters[ci];
                for (t, n) in c.tokens.iter_mut().zip(tokens.iter()) {
                    if t != n {
                        *t = WILDCARD.to_string();
                    }
                }
                c.count += 1;
                (c.id, false)
            }
            _ => {
                let id = self.clusters.len() as u32;
                self.clusters.push(Cluster {
                    id,
                    tokens,
                    count: 1,
                });
                self.buckets.entry(key).or_default().push(id as usize);
                (id, true)
            }
        }
    }

    pub fn clusters(&self) -> &[Cluster] {
        &self.clusters
    }

    pub fn get(&self, id: u32) -> Option<&Cluster> {
        self.clusters.get(id as usize)
    }

    pub fn len(&self) -> usize {
        self.clusters.len()
    }

    pub fn is_empty(&self) -> bool {
        self.clusters.is_empty()
    }
}

fn similarity(template: &[String], tokens: &[String]) -> f64 {
    if template.is_empty() {
        return 0.0;
    }
    let same = template
        .iter()
        .zip(tokens.iter())
        .filter(|(a, b)| a == b || a.as_str() == WILDCARD)
        .count();
    same as f64 / template.len() as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_numbers_and_kv() {
        assert_eq!(mask_token("42"), "<*>");
        assert_eq!(mask_token("user=alice"), "user=alice");
        assert_eq!(mask_token("id=a1b2"), "id=<*>");
        assert_eq!(mask_token("10.0.0.1:8080"), "<*>");
        assert_eq!(mask_token("timeout"), "timeout");
    }

    #[test]
    fn groups_similar_messages() {
        let mut m = TemplateMiner::default();
        let (a, new_a) = m.add("Request 123 completed in 45 ms");
        let (b, new_b) = m.add("Request 999 completed in 7 ms");
        assert_eq!(a, b);
        assert!(new_a && !new_b);
        assert_eq!(
            m.clusters()[0].template(),
            "Request <*> completed in <*> ms"
        );
        assert_eq!(m.clusters()[0].count, 2);
    }

    #[test]
    fn separates_different_messages() {
        let mut m = TemplateMiner::default();
        let (a, _) = m.add("Connection pool exhausted for db-primary");
        let (b, new_b) = m.add("User login succeeded for session abc");
        assert_ne!(a, b);
        assert!(new_b);
        assert_eq!(m.len(), 2);
    }

    #[test]
    fn merges_differing_words_into_wildcard() {
        let mut m = TemplateMiner::default();
        m.add("Cache miss for key alpha in region west");
        let (_, new) = m.add("Cache miss for key beta in region west");
        assert!(!new);
        assert_eq!(
            m.clusters()[0].template(),
            "Cache miss for key <*> in region west"
        );
    }

    #[test]
    fn empty_message_is_handled() {
        let mut m = TemplateMiner::default();
        let (id, new) = m.add("   ");
        assert!(new);
        assert_eq!(m.get(id).unwrap().template(), "<*>");
    }
}
