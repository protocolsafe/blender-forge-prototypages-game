//! Mode quasi final : une image devient un modèle texturé par l'API Meshy (image-to-3d v2), puis la forge
//! l'importe (hauteur réelle, origine au sol, décimation au budget), le rend et le contrôle comme une scène.
//! La clé est lue dans MESHY_API_KEY et n'est jamais affichée ni écrite.

use super::{absolu, base_fichier, cmd_construit, usage, Args, Usage, R};
use base64::Engine;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use std::time::{Duration, Instant};

const API: &str = "https://api.meshy.ai";
const ATTENTE_MAX: Duration = Duration::from_secs(45 * 60);
const IMAGE_MAX: u64 = 20 * 1024 * 1024;
const GLB_MAX: u64 = 512 * 1024 * 1024;
/// Options de `construit` que `meshy` transmet telles quelles.
pub const RELAIS: [&str; 6] = [
    "formats",
    "vues",
    "moteur",
    "taille",
    "echantillons",
    "angle-reference",
];

/// Adresse de l'API : MESHY_API_BASE ne sert qu'aux essais, et seulement en local.
fn base() -> R<String> {
    match std::env::var("MESHY_API_BASE") {
        Err(_) => Ok(API.into()),
        Ok(b) if b.starts_with("http://127.0.0.1:") || b.starts_with("http://localhost:") => {
            Ok(b.trim_end_matches('/').into())
        }
        Ok(_) => usage("MESHY_API_BASE n'accepte qu'une adresse locale d'essai (http://127.0.0.1:<port>)"),
    }
}

fn cle() -> R<String> {
    match std::env::var("MESHY_API_KEY") {
        Ok(k) if !k.trim().is_empty() => Ok(k.trim().to_string()),
        _ => usage(
            "MESHY_API_KEY absente. La clé se crée sur https://www.meshy.ai/settings/api \
             (l'API demande une offre payante, Pro ou plus), puis : export MESHY_API_KEY=… \
             dans le shell qui lance la forge. Sans clé, reste en mode prototype (forge construit).",
        ),
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_global(Some(Duration::from_secs(120)))
        .user_agent("blender-forge-prototypages-game")
        .build()
        .into()
}

fn attente(r: &ureq::http::Response<ureq::Body>, defaut: u64) -> Duration {
    let s = r
        .headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(defaut);
    Duration::from_secs(s.clamp(1, 60))
}

fn corps(r: &mut ureq::http::Response<ureq::Body>) -> Value {
    r.body_mut()
        .read_to_string()
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or(Value::Null)
}

/// Message clair pour un refus de l'API ; `None` si la requête peut être réessayée.
fn explique(statut: u16, v: &Value) -> Option<String> {
    let code = v["code"].as_str().unwrap_or("");
    let msg = v["message"].as_str().unwrap_or("");
    Some(match statut {
        400 => format!("requête refusée par Meshy ({code}) : {msg}"),
        401 => "clé MESHY_API_KEY refusée (absente, invalide ou révoquée) : en créer une sur https://www.meshy.ai/settings/api".into(),
        402 => "Meshy demande un paiement : crédits insuffisants, plafond atteint, ou compte sur l'offre gratuite \
                (l'API exige Pro ou plus : https://www.meshy.ai/settings/subscription)".into(),
        403 => format!("refus de Meshy (modération de l'image ou liste d'adresses IP) : {msg}"),
        404 => format!("tâche Meshy introuvable : {msg}"),
        429 if code == "pending_task_limit_reached" => {
            "trop de tâches Meshy en cours : attendre qu'une se termine, puis relancer".into()
        }
        429 | 500..=599 => return None,
        _ => format!("réponse inattendue de Meshy ({statut}) : {msg}"),
    })
}

/// Requête avec reprise sur 429 (débit) et 5xx, au plus 6 essais.
fn appel(
    faire: &dyn Fn() -> Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> R<(u16, Value, Duration)> {
    for essai in 1..=6 {
        let mut r = match faire() {
            Ok(r) => r,
            Err(e) if essai < 6 => {
                eprintln!("  réseau : {e} ; nouvel essai");
                std::thread::sleep(Duration::from_secs(5));
                continue;
            }
            Err(e) => return usage(format!("Meshy injoignable : {e}")),
        };
        let st = r.status().as_u16();
        let pause = attente(&r, 5);
        let v = corps(&mut r);
        if (200..300).contains(&st) {
            return Ok((st, v, pause));
        }
        match explique(st, &v) {
            Some(m) => return usage(m),
            None if essai < 6 => {
                eprintln!("  Meshy répond {st} ; nouvel essai dans {} s", pause.as_secs());
                std::thread::sleep(pause);
            }
            None => return usage(format!("Meshy répond encore {st} après 6 essais")),
        }
    }
    unreachable!()
}

fn data_uri(image: &Path) -> R<String> {
    let ext = image
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        _ => return usage("image .png, .jpg ou .webp attendue"),
    };
    let taille = fs::metadata(image)
        .map_err(|e| Usage(format!("{} : {e}", image.display())))?
        .len();
    if taille > IMAGE_MAX {
        return usage(format!("image de {} Mo : Meshy accepte 20 Mo au plus", taille / 1_048_576));
    }
    let octets = fs::read(image).map_err(|e| Usage(format!("{} : {e}", image.display())))?;
    Ok(format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(octets)
    ))
}

/// Corps de la requête image-to-3d à partir des options de la ligne de commande.
pub fn requete(a: &Args, image_url: &str) -> R<Value> {
    let propre = match a.option("modele").unwrap_or("standard") {
        "standard" => false,
        "propre" => true,
        _ => return usage("--modele standard (Meshy 7.5) ou propre (topologie nette, 30 000 faces au plus)"),
    };
    let mut q = json!({
        "image_url": image_url,
        "ai_model": if propre { "meshy-smart-topology-latest" } else { "latest" },
        "target_formats": ["glb"],
    });
    if a.drapeau("sans-texture") {
        q["should_texture"] = json!(false);
    } else {
        q["should_texture"] = json!(true);
        q["texture_model"] = json!("meshy-7");
        q["enable_pbr"] = json!(true);
    }
    if a.option("polygones").is_some() {
        let max = if propre { 30_000 } else { 300_000 };
        let n = a.entier("polygones", 0, 100, max)?;
        q["target_polycount"] = json!(n);
        if !propre {
            q["should_remesh"] = json!(true);
        }
    }
    match a.option("pose") {
        None => {}
        Some("a") => q["pose_mode"] = json!("a-pose"),
        Some("t") => q["pose_mode"] = json!("t-pose"),
        Some(_) => return usage("--pose a ou t (personnage en A ou en T, pour le rig)"),
    }
    Ok(q)
}

fn telecharge(url: &str, vers: &Path) -> R<u64> {
    let local = base()? != API && url.starts_with(&base()?);
    if !url.starts_with("https://") && !local {
        return usage("adresse du modèle non sécurisée (https attendu)");
    }
    // URL signée : la clé n'est jamais envoyée avec ce téléchargement.
    let mut r = agent()
        .get(url)
        .call()
        .map_err(|e| Usage(format!("téléchargement du modèle : {e}")))?;
    if r.status().as_u16() != 200 {
        return usage(format!(
            "téléchargement du modèle : réponse {} (lien expiré ? relancer avec --reprend)",
            r.status()
        ));
    }
    let tmp = vers.with_extension("glb.part");
    let mut f = fs::File::create(&tmp).map_err(|e| Usage(format!("{} : {e}", tmp.display())))?;
    let mut lecteur = r.body_mut().with_config().limit(GLB_MAX).reader();
    let mut tampon = vec![0u8; 1 << 16];
    let mut total = 0u64;
    loop {
        let n = lecteur
            .read(&mut tampon)
            .map_err(|e| Usage(format!("téléchargement du modèle : {e}")))?;
        if n == 0 {
            break;
        }
        f.write_all(&tampon[..n])
            .map_err(|e| Usage(format!("{} : {e}", tmp.display())))?;
        total += n as u64;
    }
    drop(f);
    let mut tete = [0u8; 4];
    fs::File::open(&tmp)
        .and_then(|mut f| f.read_exact(&mut tete))
        .map_err(|e| Usage(format!("{} : {e}", tmp.display())))?;
    if &tete != b"glTF" {
        let _ = fs::remove_file(&tmp);
        return usage("le fichier reçu n'est pas un .glb");
    }
    fs::rename(&tmp, vers).map_err(|e| Usage(format!("{} : {e}", vers.display())))?;
    Ok(total)
}

pub fn cmd_meshy(a: &Args) -> R<u8> {
    let image = absolu(&a.position(0)?)?;
    if !image.is_file() {
        return usage(format!("image introuvable : {}", image.display()));
    }
    let sortie = absolu(Path::new(a.option("sortie").ok_or_else(|| {
        Usage("--sortie <dossier> obligatoire".into())
    })?))?;
    let nom = a.option("nom").map(String::from).unwrap_or_else(|| {
        image
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "modele".into())
    });
    let base_nom = base_fichier(&nom);
    let hauteur = match a.option("hauteur") {
        None => None,
        Some(h) => Some(
            h.parse::<f64>()
                .ok()
                .filter(|h| (1e-3..=1e4).contains(h))
                .ok_or_else(|| Usage("--hauteur en mètres (0,001 à 10 000)".into()))?,
        ),
    };
    let budget = a.entier("budget", 50_000, 100, 10_000_000)?;
    let corps_requete = requete(a, "")?; // valide les options avant tout appel payant
    let cle = cle()?;
    let api = base()?;
    fs::create_dir_all(&sortie).map_err(|e| Usage(format!("{} : {e}", sortie.display())))?;
    let suivi = sortie.join(format!("{base_nom}-meshy.json"));
    let auth = format!("Bearer {cle}");
    let ag = agent();

    let id = match a.option("reprend") {
        Some(id) => {
            if !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') || id.is_empty() {
                return usage("--reprend <identifiant de tâche Meshy>");
            }
            println!("reprise de la tâche Meshy {id} (aucun nouveau crédit)");
            id.to_string()
        }
        None => {
            let mut q = corps_requete;
            q["image_url"] = json!(data_uri(&image)?);
            let texte = q.to_string();
            let url = format!("{api}/openapi/v2/image-to-3d");
            println!(
                "envoi de {} à Meshy ({}, {}) : cette tâche consomme des crédits",
                image.display(),
                q["ai_model"].as_str().unwrap_or(""),
                if q["should_texture"] == json!(true) { "texturé PBR" } else { "sans texture" }
            );
            let (_, t, _) = appel(&|| {
                ag.post(&url)
                    .header("Authorization", &auth)
                    .header("Content-Type", "application/json")
                    .send(texte.as_str())
            })?;
            let id = t["id"].as_str().unwrap_or("").to_string();
            if id.is_empty() {
                return usage("Meshy n'a pas renvoyé d'identifiant de tâche");
            }
            println!("tâche Meshy {id} créée (si la forge s'arrête : --reprend {id})");
            id
        }
    };
    let _ = fs::write(
        &suivi,
        serde_json::to_string_pretty(&json!({"tache": id, "image": image.display().to_string()}))
            .unwrap_or_default(),
    );

    let url = format!("{api}/openapi/v2/tasks/{id}");
    let debut = Instant::now();
    let mut dernier = -1i64;
    let tache = loop {
        let (_, t, pause) = appel(&|| ag.get(&url).header("Authorization", &auth).call())?;
        match t["status"].as_str().unwrap_or("") {
            "SUCCEEDED" => break t,
            "FAILED" | "CANCELED" => {
                let e = &t["task_error"];
                let reessai = matches!(
                    e["type"].as_str(),
                    Some("timeout" | "service_unavailable" | "server_error")
                );
                return usage(format!(
                    "tâche Meshy {} : {} ({}){}",
                    t["status"].as_str().unwrap_or(""),
                    e["message"].as_str().unwrap_or("sans message"),
                    e["type"].as_str().unwrap_or("?"),
                    if reessai { " ; erreur passagère, relancer la commande" } else { "" }
                ));
            }
            s => {
                let p = t["progress"].as_i64().unwrap_or(0);
                if p != dernier {
                    println!("  Meshy {s} {p} %");
                    dernier = p;
                }
            }
        }
        if debut.elapsed() > ATTENTE_MAX {
            return usage(format!(
                "Meshy n'a pas fini après 45 min : relancer plus tard avec --reprend {id}"
            ));
        }
        std::thread::sleep(pause);
    };

    let glb_url = tache["output"]["model_urls"]["glb"].as_str().unwrap_or("");
    if glb_url.is_empty() {
        return usage("tâche réussie mais sans fichier glb dans la réponse");
    }
    let glb = sortie.join(format!("{base_nom}-meshy.glb"));
    let n = telecharge(glb_url, &glb)?;
    println!("modèle Meshy reçu : {} ({:.1} Mo)", glb.display(), n as f64 / 1_048_576.0);

    let mut objet = json!({"nom": base_nom, "forme": "importe", "fichier": glb.file_name().map(|f| f.to_string_lossy().into_owned())});
    if let Some(h) = hauteur {
        objet["hauteur"] = json!(h);
    }
    let scene = json!({"nom": nom, "budget_triangles": budget, "objets": [objet]});
    let scene_chemin = sortie.join(format!("{base_nom}-scene.json"));
    fs::write(&scene_chemin, serde_json::to_string_pretty(&scene).unwrap_or_default())
        .map_err(|e| Usage(format!("{} : {e}", scene_chemin.display())))?;
    println!(
        "scène de retouche : {} (ajouter des « modifs » : decimation, sculpte… puis forge construit)",
        scene_chemin.display()
    );

    let mut options: HashMap<String, String> = RELAIS
        .iter()
        .filter_map(|k| a.option(k).map(|v| (k.to_string(), v.to_string())))
        .collect();
    options.insert("sortie".into(), sortie.display().to_string());
    options.insert("reference".into(), image.display().to_string());
    cmd_construit(&Args {
        positions: vec![scene_chemin.display().to_string()],
        options,
        drapeaux: HashSet::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(o: &[(&str, &str)], d: &[&str]) -> Args {
        Args {
            positions: vec![],
            options: o.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            drapeaux: d.iter().map(|x| x.to_string()).collect(),
        }
    }

    #[test]
    fn requete_meshy() {
        let q = requete(&args(&[], &[]), "x").ok().unwrap();
        assert_eq!(q["ai_model"], "latest");
        assert_eq!(q["texture_model"], "meshy-7");
        assert!(q.get("target_polycount").is_none());
        let q = requete(&args(&[("modele", "propre"), ("polygones", "12000"), ("pose", "a")], &["sans-texture"]), "x").ok().unwrap();
        assert_eq!(q["ai_model"], "meshy-smart-topology-latest");
        assert_eq!(q["target_polycount"], 12000);
        assert_eq!(q["pose_mode"], "a-pose");
        assert_eq!(q["should_texture"], false);
        assert!(q.get("should_remesh").is_none());
        assert!(requete(&args(&[("modele", "propre"), ("polygones", "40000")], &[]), "x").is_err());
        assert!(requete(&args(&[("pose", "x")], &[]), "x").is_err());
    }

    #[test]
    fn refus_expliques() {
        assert!(explique(402, &json!({})).unwrap().contains("Pro"));
        assert!(explique(401, &Value::Null).unwrap().contains("MESHY_API_KEY"));
        assert!(explique(429, &json!({"code": "rate_limit_exceeded"})).is_none());
        assert!(explique(429, &json!({"code": "pending_task_limit_reached"})).is_some());
        assert!(explique(503, &Value::Null).is_none());
    }

    #[test]
    fn image_refusee() {
        assert!(data_uri(Path::new("/x/image.gif")).is_err());
    }
}
