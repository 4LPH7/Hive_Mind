//! Static (model2vec) embeddings compiled into the binary (ADR 0010). Pure Rust, no network, no files.

use model2vec_rs::model::StaticModel;
use std::sync::OnceLock;

/// Model name and pinned revision; stored with every cached vector so a different build re-embeds.
pub const MODEL_ID: &str = env!("HIVE_SEMANTIC_MODEL_ID");

static TOKENIZER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/tokenizer.json"));
static WEIGHTS: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/model.safetensors"));
static CONFIG: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/config.json"));

/// Loaded on first use (ADR 0012: only rescue-mode searches and new notes pay the ~85 ms).
static MODEL: OnceLock<StaticModel> = OnceLock::new();

/// Unit-length vectors, one per text.
pub fn embed(texts: &[String]) -> Vec<Vec<f32>> {
    MODEL
        .get_or_init(|| {
            StaticModel::from_bytes(TOKENIZER, WEIGHTS, CONFIG, Some(true))
                .expect("embedded model is verified at build time")
        })
        .encode(texts)
}

pub fn to_blob(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

pub fn from_blob(b: &[u8]) -> Vec<f32> {
    b.as_chunks::<4>()
        .0
        .iter()
        .map(|&c| f32::from_le_bytes(c))
        .collect()
}

pub fn dot(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embeddings_are_unit_length_and_related_text_is_closer() {
        let v = embed(&[
            "car engine oil change".to_string(),
            "vehicle motor maintenance".to_string(),
            "baking sourdough bread".to_string(),
        ]);
        assert!((dot(&v[0], &v[0]) - 1.0).abs() < 1e-3);
        assert!(dot(&v[0], &v[1]) > dot(&v[0], &v[2]));
        assert_eq!(from_blob(&to_blob(&v[0])), v[0]);
    }
}
