//! Embeds potion-base-2M (MIT, 2 M paramètres, 7,8 Mo de fichiers, ~1,8 Mo en
//! mémoire après quantification int8) dans le binaire, et s'en sert pour une
//! seule chose : retrouver des vidéos dans une playlist par le sens du titre.
//!
//! Pourquoi pas pour décider d'une reprise ? Mesuré sur 22 messages d'erreur
//! réels de yt-dlp (`git log` de 0.4.0) : un modèle statique de 2 M n'arrive
//! pas à séparer « HTTP Error 429: Too Many Requests » de « private video » —
//! les deux lectures restent à moins de 0,1 l'une de l'autre, et le classement
//! change avec la formulation des ancres. Une erreur coûteuse (abandonner un
//! téléchargement rate-limité) ne peut pas reposer là-dessus ; les règles
//! déterministes d'`engine::is_retryable` s'en chargent.

use model2vec_rs::model::StaticModel;
use std::sync::OnceLock;

const MODEL: &[u8] = include_bytes!("../assets/potion-base-2M/model.safetensors");
const TOKENIZER: &[u8] = include_bytes!("../assets/potion-base-2M/tokenizer.json");
const CONFIG: &[u8] = include_bytes!("../assets/potion-base-2M/config.json");

/// Modèle chargé une fois, quantifié en int8.
fn model() -> Option<&'static StaticModel> {
    static MODEL_CACHE: OnceLock<Option<StaticModel>> = OnceLock::new();
    MODEL_CACHE
        .get_or_init(|| {
            let model = StaticModel::from_bytes(TOKENIZER, MODEL, CONFIG, None).ok()?;
            Some(model.quantize_int8())
        })
        .as_ref()
}

/// Indices des titres proches de la recherche, du plus proche au moins proche.
pub fn rank_titles(titles: &[String], query: &str) -> Vec<(usize, f32)> {
    let query = query.trim();
    if query.is_empty() {
        return Vec::new();
    }
    let Some(model) = model() else {
        return Vec::new();
    };
    let query = model.encode_single(query);
    let mut scored: Vec<(usize, f32)> = titles
        .iter()
        .enumerate()
        .map(|(index, title)| (index, cosine(&query, &model.encode_single(title))))
        .collect();
    scored.sort_by(|a, b| b.1.total_cmp(&a.1));
    scored
}

/// Garde les titres dont le score atteint `seuil` × le meilleur score.
/// Relatif à la requête : aucune valeur absolue à calibrer, et un filtre qui
/// ne trouve rien ne vide pas la liste (le premier est toujours gardé).
pub fn filter_titles(titles: &[String], query: &str, keep: f32) -> Vec<usize> {
    let ranked = rank_titles(titles, query);
    let Some(best) = ranked.first().map(|(_, score)| *score) else {
        return Vec::new();
    };
    ranked
        .into_iter()
        .filter(|(_, score)| *score >= best * keep)
        .map(|(index, _)| index)
        .collect()
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    let na: f32 = a.iter().map(|x| x * x).sum::<f32>().sqrt();
    let nb: f32 = b.iter().map(|x| x * x).sum::<f32>().sqrt();
    if na == 0.0 || nb == 0.0 {
        0.0
    } else {
        dot / (na * nb)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn playlist() -> Vec<String> {
        vec![
            "Blender 4.2 — Geometry Nodes tutorial".to_string(),
            "Cooking pasta with tomato sauce".to_string(),
            "Blender Python API: scripting addons".to_string(),
            "Speedrun world record attempt".to_string(),
        ]
    }

    #[test]
    fn embedded_model_loads() {
        assert!(model().is_some(), "le modèle embarqué doit se charger");
    }

    #[test]
    fn titles_are_ranked_by_meaning() {
        let ranked = rank_titles(&playlist(), "blender addon scripting");
        assert_eq!(ranked[0].0, 2, "le titre sur les addons sort en premier");
        assert!(
            ranked[0].1 > ranked.last().unwrap().1,
            "scores décroissants"
        );
        assert!(
            ranked.iter().position(|(i, _)| *i == 1) > Some(1),
            "la cuisine ne doit pas arriver dans les deux premiers"
        );
    }

    #[test]
    fn filter_keeps_only_the_closest() {
        let titles = playlist();
        let kept = filter_titles(&titles, "blender addon scripting", 0.8);
        assert!(kept.contains(&2), "le bon titre est gardé : {kept:?}");
        assert!(!kept.contains(&1), "la cuisine est écartée : {kept:?}");
        assert!(!kept.is_empty(), "on ne vide jamais la liste");
    }

    #[test]
    fn empty_query_keeps_everything() {
        let titles = playlist();
        assert!(rank_titles(&titles, "   ").is_empty());
    }
}
