//! Modèles Whisper ajoutés depuis un lien Hugging Face. whisper.cpp ne lit que les fichiers
//! `.bin` au format ggml : les formats Transformers (`.safetensors`) et CTranslate2
//! (faster-whisper) sont refusés.
//!
//! Avant d'ajouter un modèle, on lit chez Hugging Face, sans télécharger le fichier :
//! - sa taille et son SHA-256 (`X-Linked-Size`, `X-Linked-ETag`), qui vérifient ensuite le
//!   téléchargement comme pour les modèles du catalogue ;
//! - le commit du dépôt (`X-Repo-Commit`) : le lien enregistré y est figé, le fichier ne peut
//!   plus changer sous le même nom ;
//! - les 48 premiers octets : la signature ggml et les dimensions du modèle, qui donnent la
//!   mémoire nécessaire une fois chargé.

use crate::error::{AppError, AppResult};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::Duration;

const HOST: &str = "huggingface.co";
/// Signature d'un fichier ggml de whisper.cpp (« ggml », lu en entier 32 bits petit-boutiste).
const GGML_MAGIC: u32 = 0x6767_6d6c;
/// Signature + 11 entiers : vocabulaire, puis contexte, largeur, têtes et couches de l'encodeur
/// et du décodeur, filtres mel, type des poids.
const HEADER_BYTES: usize = 48;
const MB: u64 = 1_000_000;

fn invalid(message: impl Into<String>) -> AppError {
    AppError::Validation(message.into())
}

/// Fichier d'un dépôt Hugging Face, tel que désigné par un lien collé par l'utilisateur.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HfFile {
    /// `propriétaire/dépôt`.
    pub repo: String,
    pub revision: String,
    /// Chemin du fichier dans le dépôt.
    pub path: String,
}

impl HfFile {
    /// Lien de téléchargement direct, à la révision donnée.
    pub fn resolve_url(&self, revision: &str) -> String {
        format!("https://{HOST}/{}/resolve/{revision}/{}", self.repo, self.path)
    }

    pub fn file_name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or(&self.path)
    }
}

/// Lit un lien `https://huggingface.co/<propriétaire>/<dépôt>/(resolve|blob)/<révision>/<fichier>.bin`
/// (le lien de la page du fichier comme celui du bouton de téléchargement).
pub fn parse_url(url: &str) -> AppResult<HfFile> {
    let url = url.trim();
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| invalid("Le lien doit commencer par https://huggingface.co/"))?;
    let rest = rest.split(['?', '#']).next().unwrap_or(rest);
    let (host, rest) = rest.split_once('/').unwrap_or((rest, ""));
    if !host.eq_ignore_ascii_case(HOST) && !host.eq_ignore_ascii_case("www.huggingface.co") {
        return Err(invalid("Seuls les liens huggingface.co sont acceptés"));
    }
    let parts: Vec<&str> = rest.split('/').filter(|p| !p.is_empty()).collect();
    if parts.len() < 5 || !matches!(parts[2], "resolve" | "blob") {
        return Err(invalid(
            "Collez le lien d'un fichier du dépôt (…/resolve/main/ggml-model.bin ou …/blob/main/ggml-model.bin), pas celui de la page du modèle",
        ));
    }
    let path = parts[4..].join("/");
    if !path.to_ascii_lowercase().ends_with(".bin") {
        return Err(invalid(format!(
            "« {} » n'est pas un fichier .bin : whisper.cpp ne lit que les modèles au format ggml (les formats Transformers et faster-whisper ne fonctionnent pas)",
            path.rsplit('/').next().unwrap_or(&path)
        )));
    }
    if path.split('/').any(|segment| segment == "..") {
        return Err(invalid("Chemin de fichier invalide"));
    }
    Ok(HfFile {
        repo: format!("{}/{}", parts[0], parts[1]),
        revision: parts[3].to_string(),
        path,
    })
}

/// Dimensions d'un modèle Whisper, lues dans l'en-tête ggml.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GgmlHeader {
    pub audio_state: u32,
    pub audio_layers: u32,
    pub text_state: u32,
    pub text_layers: u32,
}

pub fn parse_ggml_header(bytes: &[u8]) -> AppResult<GgmlHeader> {
    let not_ggml = || invalid("Ce fichier n'est pas un modèle Whisper au format ggml (whisper.cpp)");
    if bytes.len() < HEADER_BYTES {
        return Err(not_ggml());
    }
    let word = |index: usize| u32::from_le_bytes(bytes[index * 4..index * 4 + 4].try_into().unwrap());
    if word(0) != GGML_MAGIC {
        return Err(not_ggml());
    }
    let header = GgmlHeader {
        audio_state: word(3),
        audio_layers: word(5),
        text_state: word(7),
        text_layers: word(9),
    };
    let plausible = |state: u32, layers: u32| (64..=8192).contains(&state) && (1..=128).contains(&layers);
    if !plausible(header.audio_state, header.audio_layers) || !plausible(header.text_state, header.text_layers) {
        return Err(not_ggml());
    }
    Ok(header)
}

/// Mémoire occupée une fois chargé : poids + caches et tampons de calcul. Les caches du
/// décodeur croissent avec ses couches × sa largeur ; constantes ajustées sur les modèles du
/// catalogue (turbo : +246 Mo, large-v3 : +549 Mo), un peu au-dessus pour medium et small.
pub fn estimate_memory(file_size: u64, header: &GgmlHeader) -> u64 {
    file_size + 205 * MB + u64::from(header.text_layers) * u64::from(header.text_state) * 8_500
}

/// Modèle ajouté par l'utilisateur, enregistré dans `custom-models.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CustomModel {
    pub id: String,
    pub label: String,
    /// Lien de téléchargement, figé au commit lu à l'ajout.
    pub url: String,
    /// Lien collé par l'utilisateur.
    pub source_url: String,
    pub file_name: String,
    pub size: u64,
    pub sha256: String,
    pub memory_bytes: u64,
}

/// Nom de fichier local sans caractère interdit par Windows.
fn safe_file_name(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' })
        .collect()
}

impl CustomModel {
    /// L'identifiant et le nom du fichier local viennent du SHA-256 : deux liens vers le même
    /// fichier donnent le même modèle.
    fn new(file: &HfFile, source_url: &str, commit: &str, size: u64, sha256: &str, header: &GgmlHeader) -> Self {
        let short = &sha256[..12];
        Self {
            id: format!("hf-{short}"),
            label: format!("{} · {}", file.repo, file.file_name()),
            url: file.resolve_url(commit),
            source_url: source_url.trim().to_string(),
            file_name: format!("hf-{short}-{}", safe_file_name(file.file_name())),
            size,
            sha256: sha256.to_string(),
            memory_bytes: estimate_memory(size, header),
        }
    }
}

fn header_str<'a>(response: &'a reqwest::Response, name: &str) -> Option<&'a str> {
    response.headers().get(name).and_then(|v| v.to_str().ok()).map(str::trim)
}

/// Lit chez Hugging Face ce qu'il faut pour ajouter le modèle (voir l'en-tête du module).
pub async fn fetch(url: &str) -> AppResult<CustomModel> {
    let file = parse_url(url)?;
    let unavailable = |e: reqwest::Error| AppError::Validation(format!("Hugging Face injoignable : {e}"));

    // HEAD sans suivre la redirection : les en-têtes X-Linked-* sont sur la réponse de Hugging
    // Face, pas sur celle du stockage vers lequel elle renvoie.
    let head_client = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(unavailable)?;
    let response = head_client.head(file.resolve_url(&file.revision)).send().await.map_err(unavailable)?;
    let status = response.status();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Err(invalid("Dépôt privé ou soumis à conditions d'accès : non pris en charge"));
    }
    if status == reqwest::StatusCode::NOT_FOUND {
        return Err(invalid("Fichier introuvable sur Hugging Face : vérifiez le lien"));
    }
    if !status.is_success() && !status.is_redirection() {
        return Err(invalid(format!("Hugging Face a répondu {status}")));
    }
    let size = header_str(&response, "x-linked-size").and_then(|v| v.parse::<u64>().ok());
    let sha256 = header_str(&response, "x-linked-etag").map(|v| v.trim_matches('"').to_ascii_lowercase());
    let commit = header_str(&response, "x-repo-commit").map(str::to_string);
    let (Some(size), Some(sha256), Some(commit)) = (size, sha256, commit) else {
        return Err(invalid("Ce fichier n'est pas un modèle (fichier texte du dépôt, sans taille ni empreinte)"));
    };
    if sha256.len() != 64 || !sha256.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(invalid("Empreinte SHA-256 du fichier illisible"));
    }

    // Début du fichier, au commit lu ci-dessus.
    let client = Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(60))
        .build()
        .map_err(unavailable)?;
    let response = client
        .get(file.resolve_url(&commit))
        .header(reqwest::header::RANGE, format!("bytes=0-{}", HEADER_BYTES - 1))
        .send()
        .await
        .map_err(unavailable)?;
    if !response.status().is_success() {
        return Err(invalid(format!("Lecture du début du fichier : Hugging Face a répondu {}", response.status())));
    }
    let mut head = Vec::with_capacity(HEADER_BYTES);
    let mut stream = response;
    // Un serveur qui ignore Range renverrait tout le fichier : on s'arrête aux premiers octets.
    while head.len() < HEADER_BYTES {
        match stream.chunk().await.map_err(unavailable)? {
            Some(chunk) => head.extend_from_slice(&chunk),
            None => break,
        }
    }
    let header = parse_ggml_header(&head)?;
    Ok(CustomModel::new(&file, url, &commit, size, &sha256, &header))
}

pub fn load(path: &Path) -> Vec<CustomModel> {
    match std::fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
            log::warn!("[HfModels] {} illisible : {e}", path.display());
            Vec::new()
        }),
        Err(_) => Vec::new(),
    }
}

/// Écrit la liste d'un coup (fichier temporaire puis renommage).
pub fn save(path: &Path, models: &[CustomModel]) -> AppResult<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string_pretty(models)?)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRENCH: &str = "https://huggingface.co/bofenghuang/whisper-large-v3-french/resolve/main/ggml-model-q5_0.bin";

    #[test]
    fn download_and_page_links_are_both_accepted() {
        let file = parse_url(FRENCH).unwrap();
        assert_eq!(
            file,
            HfFile {
                repo: "bofenghuang/whisper-large-v3-french".into(),
                revision: "main".into(),
                path: "ggml-model-q5_0.bin".into(),
            }
        );
        let page = parse_url(" https://huggingface.co/ggerganov/whisper.cpp/blob/main/sub/ggml-tiny.bin?download=true ").unwrap();
        assert_eq!(page.path, "sub/ggml-tiny.bin");
        assert_eq!(page.file_name(), "ggml-tiny.bin");
        assert_eq!(
            page.resolve_url("abc123"),
            "https://huggingface.co/ggerganov/whisper.cpp/resolve/abc123/sub/ggml-tiny.bin"
        );
    }

    #[test]
    fn other_links_are_refused_with_a_reason() {
        let reason = |url: &str| parse_url(url).unwrap_err().to_string();
        assert!(reason("http://huggingface.co/a/b/resolve/main/m.bin").contains("https://"));
        assert!(reason("https://example.com/a/b/resolve/main/m.bin").contains("huggingface.co"));
        assert!(reason("https://huggingface.co/openai/whisper-large-v3").contains("lien d'un fichier"));
        assert!(reason("https://huggingface.co/openai/whisper-large-v3/resolve/main/model.safetensors").contains("ggml"));
        assert!(reason("https://huggingface.co/a/b/resolve/main/../x.bin").contains("invalide"));
    }

    /// En-tête réel de ggml-large-v3-french-q5_0.bin.
    fn large_v3_header() -> Vec<u8> {
        [GGML_MAGIC, 51_866, 1_500, 1_280, 20, 32, 448, 1_280, 20, 32, 128, 2_008]
            .iter()
            .flat_map(|w| w.to_le_bytes())
            .collect()
    }

    #[test]
    fn the_ggml_header_gives_the_model_dimensions() {
        let header = parse_ggml_header(&large_v3_header()).unwrap();
        assert_eq!(header, GgmlHeader { audio_state: 1_280, audio_layers: 32, text_state: 1_280, text_layers: 32 });
        assert!(parse_ggml_header(b"PK\x03\x04 ceci est une archive zip, pas un modele ggml....").is_err());
        assert!(parse_ggml_header(&large_v3_header()[..20]).is_err());
        let mut absurd = large_v3_header();
        absurd[36..40].copy_from_slice(&0u32.to_le_bytes()); // zéro couche de décodeur
        assert!(parse_ggml_header(&absurd).is_err());
    }

    #[test]
    fn memory_estimate_stays_close_to_the_catalog_measures() {
        let close = |estimate: u64, measured: u64| estimate >= measured && estimate <= measured + 60 * MB;
        let dims = |text_layers, text_state| GgmlHeader { audio_state: text_state, audio_layers: 32, text_state, text_layers };
        // large-v3 français (1 630 Mo mesurés), turbo q8_0 (1 120), medium q5_0 (920), small q5_1 (420).
        assert!(close(estimate_memory(1_081_140_203, &dims(32, 1_280)), 1_630 * MB));
        assert!(close(estimate_memory(874_188_075, &dims(4, 1_280)), 1_120 * MB));
        assert!(close(estimate_memory(539_212_467, &dims(24, 1_024)), 920 * MB));
        assert!(close(estimate_memory(190_085_487, &dims(12, 768)), 420 * MB));
    }

    #[test]
    fn the_id_and_file_name_come_from_the_sha256() {
        let file = parse_url("https://huggingface.co/a/b/blob/main/ggml model:1.bin").unwrap();
        let header = parse_ggml_header(&large_v3_header()).unwrap();
        let sha = "d8da7cb6cdadfac47829abf46fe8cd36fcfef06db5601bfd8acbcd40579010a5";
        let model = CustomModel::new(&file, "  lien collé ", "90a7cd1f", 1_000, sha, &header);
        assert_eq!(model.id, "hf-d8da7cb6cdad");
        assert_eq!(model.file_name, "hf-d8da7cb6cdad-ggml_model_1.bin");
        assert_eq!(model.label, "a/b · ggml model:1.bin");
        assert_eq!(model.url, "https://huggingface.co/a/b/resolve/90a7cd1f/ggml model:1.bin");
        assert_eq!(model.source_url, "lien collé");
    }

    #[test]
    fn the_list_survives_a_save_and_load() {
        let dir = std::env::temp_dir().join(format!("meetscribe-test-hf-{}", uuid::Uuid::new_v4()));
        let path = dir.join("custom-models.json");
        assert!(load(&path).is_empty());
        let file = parse_url(FRENCH).unwrap();
        let header = parse_ggml_header(&large_v3_header()).unwrap();
        let model = CustomModel::new(&file, FRENCH, "c0ffee", 42, &"a".repeat(64), &header);
        save(&path, std::slice::from_ref(&model)).unwrap();
        assert_eq!(load(&path), [model]);
        std::fs::write(&path, "pas du json").unwrap();
        assert!(load(&path).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Lecture réelle chez Hugging Face (sans télécharger le modèle) :
    /// `cargo test reads_a_real_model_from_hugging_face -- --ignored --nocapture`
    #[tokio::test]
    #[ignore = "accès réseau à huggingface.co"]
    async fn reads_a_real_model_from_hugging_face() {
        let model = fetch(FRENCH).await.unwrap();
        println!("{model:#?}");
        assert_eq!(model.size, 1_081_140_203);
        assert_eq!(model.sha256, "d8da7cb6cdadfac47829abf46fe8cd36fcfef06db5601bfd8acbcd40579010a5");
        assert!(!model.url.contains("/resolve/main/"), "lien figé au commit");
        assert!(fetch("https://huggingface.co/openai/whisper-large-v3/resolve/main/model.safetensors").await.is_err());
        let error = fetch("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/README.md.bin").await.unwrap_err();
        println!("{error}");
    }
}
