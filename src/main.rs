//! Forge 3D (skill blender-forge-prototypages-game) : une scène décrite en JSON devient un modèle Blender (.blend, .glb…),
//! des rendus sous plusieurs angles et un rapport mesuré (triangles, cotes, arêtes ouvertes).
//! Blender ne se pilote qu'en Python : forge embarque son programme Blender, le donne à `blender -b`
//! avec la scène déjà vérifiée et normalisée, puis contrôle le résultat.

mod cao;
mod meshy;

use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

const PROGRAMME_BLENDER: &str = include_str!("blender.py.txt");

const AIDE: &str = "Forge 3D (skill blender-forge-prototypages-game) : une scène JSON devient un modèle Blender vérifié.

  forge verifie   <scene.json>                    vérifie la scène sans lancer Blender
  forge construit <scene.json> --sortie <dossier> [--formats glb,stl,obj,fbx] [--vues trois-quarts,face,profil,dessus]
                  [--moteur eevee|cycles|apercu] [--taille 768] [--echantillons 64] [--reference image.png] [--angle-reference az,el] [--sans-rendu]
                                                  construit le modèle, l'exporte, le rend sous chaque vue, fait la
                                                  planche (référence en premier) et contrôle le rapport
  forge meshy     <image> --sortie <dossier> [--nom n] [--hauteur m] [--budget triangles] [--modele standard|propre]
                  [--polygones n] [--pose a|t] [--sans-texture] [--reprend <tâche>] [options de rendu de construit]
                                                  mode quasi final : l'API Meshy fait le modèle texturé depuis
                                                  l'image (clé dans MESHY_API_KEY, crédits payants), la forge
                                                  l'importe, le met à la hauteur, le rend et le contrôle ; la
                                                  scène écrite (forme « importe ») sert aux retouches
  forge cao       <piece.json> --sortie <dossier> [--sans-rendu] [options de rendu de construit]
                                                  mode CAO : la pièce décrite en millimètres (primitives,
                                                  extrusions, révolutions, booléens, répétitions) devient un
                                                  solide exact, exporté en .step et .stl, mesuré (cotes,
                                                  volume, masse) puis rendu sur une planche
  forge script                                    affiche le programme Blender embarqué (pour relecture)

Blender 4.2 ou plus : `blender` dans le PATH, ou son chemin dans FORGE_BLENDER.
Code de sortie : 0 conforme, 1 défaut trouvé, 2 usage, scène invalide ou échec de Blender.";

const FORMES: [&str; 15] = [
    "cube",
    "plan",
    "sphere",
    "icosphere",
    "cylindre",
    "cone",
    "tore",
    "profil",
    "revolution",
    "tube",
    "meche",
    "sections",
    "metaboules",
    "maillage",
    "importe",
];
const MODIFS: [&str; 14] = [
    "biseau",
    "subdivision",
    "miroir",
    "reseau",
    "reseau_circulaire",
    "booleen",
    "epaisseur",
    "deformation",
    "decimation",
    "remaillage",
    "deplacement",
    "soudure",
    "fusion",
    "sculpte",
];
const VUES: [&str; 7] = [
    "trois-quarts",
    "face",
    "profil",
    "dessus",
    "arriere",
    "trois-quarts-arriere",
    "dessous",
];
const FORMATS: [&str; 4] = ["glb", "stl", "obj", "fbx"];
const LUMIERES: [&str; 4] = ["soleil", "point", "zone", "spot"];
const BUDGET_DEFAUT: f64 = 50_000.0;
const TOLERANCE_COTES: f64 = 0.10;

struct Usage(String);
type R<T> = Result<T, Usage>;

fn usage<T>(m: impl Into<String>) -> R<T> {
    Err(Usage(m.into()))
}

/// Erreurs (bloquantes) et alertes (à juger) trouvées dans la scène.
#[derive(Default)]
struct Constats {
    erreurs: Vec<String>,
    alertes: Vec<String>,
}

impl Constats {
    fn err(&mut self, m: String) {
        self.erreurs.push(m);
    }
    fn alerte(&mut self, m: String) {
        self.alertes.push(m);
    }
}

fn nombre(v: Option<&Value>) -> Option<f64> {
    v.and_then(Value::as_f64).filter(|x| x.is_finite())
}

/// Liste de nombres de longueur `n` (ou None si absente ou mal formée).
fn vecteur(v: Option<&Value>, n: usize) -> Option<Vec<f64>> {
    let a = v?.as_array()?;
    let xs: Vec<f64> = a
        .iter()
        .filter_map(|x| x.as_f64().filter(|x| x.is_finite()))
        .collect();
    (a.len() == n && xs.len() == n).then_some(xs)
}

fn points(v: Option<&Value>, dim: usize) -> Option<Vec<Vec<f64>>> {
    v?.as_array()?
        .iter()
        .map(|p| vecteur(Some(p), dim))
        .collect()
}

/// Couleur « #rrggbb » ou « #rgb » en sRGB 0..1.
fn couleur_srgb(t: &str) -> Option<[f64; 3]> {
    let h = t.strip_prefix('#')?;
    let h: String = match h.len() {
        3 => h.chars().flat_map(|c| [c, c]).collect(),
        6 => h.to_string(),
        _ => return None,
    };
    let c = |i: usize| {
        u8::from_str_radix(&h[i..i + 2], 16)
            .ok()
            .map(|x| x as f64 / 255.0)
    };
    Some([c(0)?, c(2)?, c(4)?])
}

fn lineaire(c: f64) -> f64 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn couleur_lin(t: &str) -> Option<Value> {
    couleur_srgb(t).map(|c| json!(c.map(|x| (lineaire(x) * 1e5).round() / 1e5)))
}

/// Nom de fichier sûr tiré du nom du modèle.
fn base_fichier(nom: &str) -> String {
    let mut s = String::new();
    for c in nom.to_lowercase().chars() {
        let c = match c {
            'à' | 'â' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            c if c.is_ascii_alphanumeric() => c,
            _ => '-',
        };
        if c != '-' || !s.ends_with('-') {
            s.push(c);
        }
    }
    let s = s.trim_matches('-').chars().take(60).collect::<String>();
    if s.is_empty() {
        "modele".into()
    } else {
        s
    }
}

fn borne(
    c: &mut Constats,
    ou: &str,
    cle: &str,
    v: Option<&Value>,
    min: f64,
    max: f64,
    oblig: bool,
) -> Option<f64> {
    match (v, nombre(v)) {
        (None, _) if !oblig => None,
        (_, Some(x)) if (min..=max).contains(&x) => Some(x),
        _ => {
            c.err(format!(
                "{ou} : « {cle} » doit être un nombre entre {min} et {max}"
            ));
            None
        }
    }
}

fn entier(
    c: &mut Constats,
    ou: &str,
    cle: &str,
    v: Option<&Value>,
    min: u64,
    max: u64,
) -> Option<u64> {
    match v {
        None => None,
        Some(x) => match x.as_u64().filter(|n| (min..=max).contains(n)) {
            Some(n) => Some(n),
            None => {
                c.err(format!(
                    "{ou} : « {cle} » doit être un entier entre {min} et {max}"
                ));
                None
            }
        },
    }
}

/// Étendue approchée d'un objet (plus grande dimension, en mètres), pour juger les réglages coûteux.
fn etendue(o: &Value) -> f64 {
    let ecart = |pts: &[Vec<f64>]| -> f64 {
        (0..pts.first().map_or(0, Vec::len))
            .map(|k| {
                let (a, b) = pts
                    .iter()
                    .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[k]), b.max(p[k])));
                b - a
            })
            .fold(0.0, f64::max)
    };
    match o["forme"].as_str().unwrap_or("") {
        "tore" => vecteur(o.get("rayons"), 2).map_or(0.0, |r| 2.0 * (r[0] + r[1])),
        "profil" => points(o.get("points"), 2).map_or(0.0, |p| {
            ecart(&p).max(nombre(o.get("profondeur")).unwrap_or(0.0))
        }),
        "revolution" => points(o.get("points"), 2).map_or(0.0, |p| {
            let r = p.iter().map(|q| q[0]).fold(0.0, f64::max);
            (2.0 * r).max(ecart(&p))
        }),
        "tube" => points(o.get("chemin"), 3).map_or(0.0, |p| {
            ecart(&p) + 2.0 * nombre(o.get("rayon")).unwrap_or(0.0)
        }),
        "meche" => points(o.get("chemin"), 3).map_or(0.0, |p| {
            let r = o["rayons"].as_array().into_iter().flatten()
                .filter_map(|r| nombre(Some(r))).fold(0.0, f64::max);
            ecart(&p) + 2.0 * r
        }),
        "sections" => o["sections"].as_array().map_or(0.0, |ss| {
            let p: Vec<Vec<f64>> = ss.iter().filter_map(centre_section).collect();
            let r = ss
                .iter()
                .flat_map(|x| ["rx", "ry", "ry_avant", "ry_arriere"].map(|k| nombre(x.get(k))))
                .flatten()
                .fold(0.0, f64::max);
            ecart(&p) + 2.0 * r
        }),
        "metaboules" => o["boules"].as_array().map_or(0.0, |bs| {
            let p: Vec<Vec<f64>> = bs
                .iter()
                .filter_map(|b| vecteur(b.get("position"), 3))
                .collect();
            let r = bs
                .iter()
                .filter_map(|b| nombre(b.get("rayon")))
                .fold(0.0, f64::max);
            ecart(&p) + 2.0 * r
        }),
        "maillage" => points(o.get("sommets"), 3).map_or(0.0, |p| ecart(&p)),
        "importe" => nombre(o.get("hauteur")).unwrap_or(1.0),
        _ => vecteur(o.get("taille"), 3).map_or(0.0, |t| t.into_iter().fold(0.0, f64::max)),
    }
}

/// Centre d'une section de « sections » : `centre` [x, y, z], ou `z` seul pour [0, 0, z].
fn centre_section(x: &Value) -> Option<Vec<f64>> {
    match (vecteur(x.get("centre"), 3), nombre(x.get("z"))) {
        (Some(c), None) => Some(c),
        (None, Some(z)) => Some(vec![0.0, 0.0, z]),
        _ => None,
    }
}

const COUPS: [&str; 5] = ["gonfle", "creuse", "aplatit", "pince", "tire"];

/// Valide et normalise une forme « sections » (loft) : chaque section devient
/// {centre, rx, ryf, ryb, exposant} ; renvoie None si une erreur a été signalée.
fn normalise_sections(c: &mut Constats, ou: &str, o: &Value) -> Option<Value> {
    let avant = c.erreurs.len();
    let ferme = o["ferme"].as_bool().unwrap_or(false);
    if o.get("ferme").is_some_and(|v| !v.is_boolean()) {
        c.err(format!("{ou} : « ferme » true ou false"));
    }
    let min = if ferme { 3 } else { 2 };
    let mut sortie = Vec::new();
    match o["sections"].as_array() {
        Some(ss) if ss.len() >= min && ss.len() <= 200 => {
            for (j, x) in ss.iter().enumerate() {
                let ous = format!("{ou}, section n°{}", j + 1);
                let centre = centre_section(x);
                if centre.is_none() {
                    c.err(format!("{ous} : « centre » [x, y, z] ou « z » (l'un des deux)"));
                }
                let rx = borne(c, &ous, "rx", x.get("rx"), 0.0, 1e6, true);
                let ry = borne(c, &ous, "ry", x.get("ry"), 0.0, 1e6, false);
                let ryf = borne(c, &ous, "ry_avant", x.get("ry_avant"), 0.0, 1e6, false).or(ry).or(rx);
                let ryb = borne(c, &ous, "ry_arriere", x.get("ry_arriere"), 0.0, 1e6, false).or(ry).or(rx);
                let e = borne(c, &ous, "exposant", x.get("exposant"), 0.5, 10.0, false).unwrap_or(2.0);
                sortie.push(json!({"centre": centre, "rx": rx, "ryf": ryf, "ryb": ryb, "exposant": e}));
            }
        }
        _ => c.err(format!(
            "{ou} : « sections » [{{z ou centre, rx, ry ou ry_avant/ry_arriere, exposant?}}, …] : de {min} à 200 sections"
        )),
    }
    let bouts_ok = |v: &Value| matches!(v.as_str(), Some("rond" | "plat" | "pointe" | "ouvert"));
    let bouchons = match o.get("bouchons") {
        None => json!(["rond", "rond"]),
        Some(v) if bouts_ok(v) => json!([v, v]),
        Some(Value::Array(a)) if a.len() == 2 && a.iter().all(bouts_ok) => json!(a),
        Some(_) => {
            c.err(format!("{ou} : « bouchons » \"rond\", \"plat\", \"pointe\" ou \"ouvert\", ou deux d'entre eux [début, fin]"));
            json!(["rond", "rond"])
        }
    };
    entier(c, ou, "pas", o.get("pas"), 1, 16);
    if o.get("orientation").is_some() && !matches!(o["orientation"].as_str(), Some("chemin" | "horizontale")) {
        c.err(format!("{ou} : « orientation » \"chemin\" (sections perpendiculaires à la ligne des centres) ou \"horizontale\""));
    }
    if o.get("lateral").is_some() && vecteur(o.get("lateral"), 3).is_none_or(|h| h.iter().all(|x| *x == 0.0)) {
        c.err(format!("{ou} : « lateral » [x, y, z] non nul : la direction de « rx » sur la première section"));
    }
    (c.erreurs.len() == avant).then(|| json!({"sections": sortie, "bouchons": bouchons, "ferme": ferme}))
}

/// Aire signée d'un polygone 2D (formule du lacet).
fn aire(p: &[Vec<f64>]) -> f64 {
    (0..p.len())
        .map(|i| p[i][0] * p[(i + 1) % p.len()][1] - p[(i + 1) % p.len()][0] * p[i][1])
        .sum::<f64>()
        / 2.0
}

fn verifie_forme(c: &mut Constats, ou: &str, o: &Value) {
    let f = o["forme"].as_str().unwrap_or("");
    let taille = |c: &mut Constats, dims: usize| match vecteur(o.get("taille"), 3) {
        Some(t) if t[..dims].iter().all(|x| *x > 0.0) => {}
        _ => c.err(format!(
            "{ou} : « taille » [x, y, z] en mètres, strictement positive, est obligatoire"
        )),
    };
    match f {
        "cube" | "sphere" | "icosphere" | "cylindre" | "cone" => taille(c, 3),
        "plan" => taille(c, 2),
        _ => {}
    }
    entier(c, ou, "segments", o.get("segments"), 3, 256);
    match f {
        "icosphere" => {
            entier(c, ou, "niveaux", o.get("niveaux"), 1, 6);
        }
        "cone" => {
            borne(c, ou, "sommet", o.get("sommet"), 0.0, 1.0, false);
        }
        "tore" => match vecteur(o.get("rayons"), 2) {
            Some(r) if r[1] > 0.0 && r[0] > r[1] => {
                entier(c, ou, "segments_section", o.get("segments_section"), 3, 128);
            }
            _ => c.err(format!(
                "{ou} : « rayons » [majeur, mineur] avec majeur > mineur > 0"
            )),
        },
        "profil" => {
            match points(o.get("points"), 2) {
                Some(p) if p.len() >= 3 && aire(&p).abs() > 1e-12 => {}
                _ => c.err(format!("{ou} : « points » [[x, y], …] : au moins 3 points formant une surface non nulle")),
            }
            borne(c, ou, "profondeur", o.get("profondeur"), 1e-6, 1e6, true);
        }
        "revolution" => match points(o.get("points"), 2) {
            Some(p)
                if p.len() >= 2
                    && p.iter().all(|q| q[0] >= 0.0)
                    && p.iter().any(|q| q[0] > 0.0) => {}
            _ => c.err(format!(
                "{ou} : « points » [[rayon, z], …] : au moins 2 points, rayons positifs ou nuls"
            )),
        },
        "tube" => {
            if points(o.get("chemin"), 3).is_none_or(|p| p.len() < 2) {
                c.err(format!(
                    "{ou} : « chemin » [[x, y, z], …] : au moins 2 points"
                ));
            }
            borne(c, ou, "rayon", o.get("rayon"), 1e-6, 1e6, true);
        }
        "meche" => {
            let n = points(o.get("chemin"), 3).map(|p| p.len());
            if n.is_none_or(|n| n < 2) {
                c.err(format!("{ou} : « chemin » [[x, y, z], …] : au moins 2 points"));
            }
            let rayons_ok = o["rayons"].as_array().is_some_and(|rs| {
                let v: Vec<f64> = rs.iter().filter_map(|r| nombre(Some(r))).collect();
                v.len() == rs.len()
                    && (v.len() == 2 || Some(v.len()) == n)
                    && v.iter().all(|r| (0.0..1e6).contains(r))
                    && v.iter().any(|r| *r > 0.0)
            });
            if !rayons_ok {
                c.err(format!("{ou} : « rayons » [début, fin] ou un rayon par point du chemin, positifs ou nuls (0 = pointe)"));
            }
            borne(c, ou, "aplati", o.get("aplati"), 0.05, 1.0, false);
            if o.get("haut").is_some() && vecteur(o.get("haut"), 3).is_none_or(|h| h.iter().all(|x| *x == 0.0)) {
                c.err(format!("{ou} : « haut » [x, y, z] non nul : la direction de l'épaisseur quand la mèche est aplatie"));
            }
        }
        "metaboules" => {
            let ok = o["boules"].as_array().is_some_and(|bs| {
                !bs.is_empty()
                    && bs.iter().all(|b| {
                        vecteur(b.get("position"), 3).is_some()
                            && nombre(b.get("rayon")).is_some_and(|r| r > 0.0)
                            && b.get("taille").is_none_or(|t| {
                                vecteur(Some(t), 3).is_some_and(|t| t.iter().all(|x| *x > 0.0))
                            })
                    })
            });
            if !ok {
                c.err(format!("{ou} : « boules » [{{position: [x, y, z], rayon, taille?: [x, y, z]}}, …] : au moins une"));
            }
            if let Some(r) = borne(c, ou, "resolution", o.get("resolution"), 1e-5, 1e6, false) {
                if etendue(o) / r > 300.0 {
                    c.err(format!("{ou} : « resolution » {r} trop fine pour sa taille (plus de 300 cellules par côté)"));
                }
            }
        }
        "maillage" => {
            let n = points(o.get("sommets"), 3).map(|s| s.len());
            let faces_ok = o["faces"].as_array().is_some_and(|fs| {
                !fs.is_empty()
                    && fs.iter().all(|f| {
                        f.as_array().is_some_and(|ix| {
                            let ix: Vec<u64> = ix.iter().filter_map(Value::as_u64).collect();
                            let uniques: HashSet<&u64> = ix.iter().collect();
                            ix.len() >= 3
                                && uniques.len() == ix.len()
                                && ix.iter().all(|i| n.is_some_and(|n| (*i as usize) < n))
                        })
                    })
            });
            if n.is_none() || !faces_ok {
                c.err(format!("{ou} : « sommets » [[x, y, z], …] et « faces » [[i, j, k…], …] valides (indices existants, 3 au moins)"));
            }
        }
        "importe" => {
            let ext = o["fichier"]
                .as_str()
                .and_then(|f| Path::new(f).extension())
                .map(|e| e.to_string_lossy().to_lowercase());
            if !matches!(ext.as_deref(), Some("glb" | "gltf" | "stl")) {
                c.err(format!("{ou} : « fichier » chemin d'un .glb, .gltf ou .stl (relatif à la scène)"));
            }
            borne(c, ou, "hauteur", o.get("hauteur"), 1e-3, 1e4, false);
        }
        _ => {}
    }
}

fn verifie_modif(c: &mut Constats, ou: &str, m: &Value, o: &Value, noms: &HashSet<String>) {
    let t = m["type"].as_str().unwrap_or("");
    let ou = format!("{ou}, modif « {t} »");
    let ou = ou.as_str();
    match t {
        "biseau" => {
            borne(c, ou, "largeur", m.get("largeur"), 1e-7, 1e3, true);
            entier(c, ou, "segments", m.get("segments"), 1, 12);
        }
        "sculpte" => match m["coups"].as_array() {
            Some(cs) if !cs.is_empty() && cs.len() <= 64 => {
                for (j, x) in cs.iter().enumerate() {
                    let ouc = format!("{ou}, coup n°{}", j + 1);
                    let mode = x["mode"].as_str().unwrap_or("");
                    if !COUPS.contains(&mode) {
                        c.err(format!("{ouc} : « mode » parmi {}", COUPS.join(", ")));
                    }
                    if vecteur(x.get("centre"), 3).is_none() {
                        c.err(format!("{ouc} : « centre » [x, y, z] en coordonnées de la scène"));
                    }
                    borne(c, &ouc, "rayon", x.get("rayon"), 1e-6, 1e6, true);
                    if matches!(mode, "aplatit" | "pince") {
                        borne(c, &ouc, "force", x.get("force"), 0.0, 1.0, true);
                    } else {
                        borne(c, &ouc, "force", x.get("force"), 0.0, 1e3, true);
                    }
                    let dir = x.get("direction");
                    if (mode == "tire" && dir.is_none())
                        || dir.is_some() && vecteur(dir, 3).is_none_or(|d| d.iter().all(|v| *v == 0.0))
                    {
                        c.err(format!("{ouc} : « direction » [x, y, z] non nulle (obligatoire pour « tire »)"));
                    }
                    if x.get("miroir").is_some_and(|v| !v.is_boolean()) {
                        c.err(format!("{ouc} : « miroir » true ou false (répète le coup en x opposé)"));
                    }
                }
            }
            _ => c.err(format!("{ou} : « coups » [{{centre, rayon, force, mode, direction?, miroir?}}, …] : de 1 à 64")),
        },
        "subdivision" => {
            if m.get("niveaux").is_none() {
                c.err(format!("{ou} : « niveaux » (1 à 4) obligatoire"));
            }
            entier(c, ou, "niveaux", m.get("niveaux"), 1, 4);
        }
        "miroir" => {
            let ok = m["axes"]
                .as_str()
                .is_some_and(|a| !a.is_empty() && a.chars().all(|x| "xyz".contains(x)));
            if !ok {
                c.err(format!(
                    "{ou} : « axes » : lettres parmi x, y, z (ex. \"x\" ou \"xy\")"
                ));
            }
        }
        "reseau" => {
            if m.get("nombre").is_none() || vecteur(m.get("pas"), 3).is_none() {
                c.err(format!(
                    "{ou} : « nombre » et « pas » [x, y, z] en mètres obligatoires"
                ));
            }
            entier(c, ou, "nombre", m.get("nombre"), 2, 1000);
        }
        "reseau_circulaire" => {
            if m.get("nombre").is_none() {
                c.err(format!("{ou} : « nombre » obligatoire"));
            }
            entier(c, ou, "nombre", m.get("nombre"), 2, 360);
            if m.get("axe")
                .is_some_and(|a| !matches!(a.as_str(), Some("x" | "y" | "z")))
            {
                c.err(format!("{ou} : « axe » x, y ou z"));
            }
            if o.get("decale").is_none() {
                c.alerte(format!("{ou} : sans « decale », les copies tournent sur place autour de l'origine de l'objet"));
            }
        }
        "booleen" => {
            if !matches!(
                m["operation"].as_str(),
                Some("difference" | "union" | "intersection")
            ) {
                c.err(format!(
                    "{ou} : « operation » difference, union ou intersection"
                ));
            }
            match m["objet"].as_str() {
                Some(n) if n == o["nom"].as_str().unwrap_or("") => {
                    c.err(format!("{ou} : un objet ne se coupe pas lui-même"))
                }
                Some(n) if noms.contains(n) => {}
                _ => c.err(format!("{ou} : « objet » doit nommer un objet de la scène")),
            }
        }
        "epaisseur" => {
            borne(c, ou, "valeur", m.get("valeur"), -1e3, 1e3, true);
            borne(c, ou, "decalage", m.get("decalage"), -1.0, 1.0, false);
        }
        "deformation" => match m["genre"].as_str() {
            Some("torsion" | "courbure") => {
                borne(c, ou, "angle", m.get("angle"), -3600.0, 3600.0, true);
            }
            Some("effilement" | "etirement") => {
                borne(c, ou, "facteur", m.get("facteur"), -10.0, 10.0, true);
            }
            _ => c.err(format!(
                "{ou} : « genre » torsion, courbure, effilement ou etirement"
            )),
        },
        "decimation" => {
            borne(c, ou, "ratio", m.get("ratio"), 0.01, 1.0, true);
        }
        "remaillage" => {
            if let Some(v) = borne(c, ou, "taille", m.get("taille"), 1e-6, 1e3, true) {
                if etendue(o) / v > 400.0 {
                    c.err(format!("{ou} : « taille » {v} m trop fine pour un objet de {:.3} m (plus de 400 voxels par côté)", etendue(o)));
                }
            }
        }
        "deplacement" => {
            borne(c, ou, "force", m.get("force"), -1e3, 1e3, true);
            borne(c, ou, "echelle", m.get("echelle"), 1e-4, 1e3, false);
            if m.get("texture")
                .is_some_and(|x| !matches!(x.as_str(), Some("nuages" | "voronoi")))
            {
                c.err(format!("{ou} : « texture » nuages ou voronoi"));
            }
            if !o["modifs"]
                .as_array()
                .is_some_and(|ms| ms.iter().any(|x| x["type"] == "subdivision"))
                && !matches!(o["forme"].as_str(), Some("icosphere" | "metaboules"))
            {
                c.alerte(format!("{ou} : sans subdivision avant lui, le déplacement n'a presque pas de sommets à bouger"));
            }
        }
        "soudure" => {
            borne(c, ou, "distance", m.get("distance"), 0.0, 1.0, false);
        }
        "fusion" => {
            match m["objets"].as_array() {
                Some(ps) if !ps.is_empty() => {
                    for p in ps {
                        match p.as_str() {
                            Some(n) if n == o["nom"].as_str().unwrap_or("") => {
                                c.err(format!("{ou} : un objet ne fusionne pas avec lui-même"))
                            }
                            Some(n) if noms.contains(n) => {}
                            _ => c.err(format!("{ou} : « objets » : noms d'outils de la scène")),
                        }
                    }
                }
                _ => c.err(format!("{ou} : « objets » : liste non vide des parties (outils) à fondre dans cet objet")),
            }
            if let Some(v) = borne(c, ou, "voxel", m.get("voxel"), 1e-5, 1e3, true) {
                if etendue(o) / v > 400.0 {
                    c.alerte(format!("{ou} : « voxel » {v} m très fin pour un objet de {:.3} m : calcul long et maillage lourd (ajoute une décimation)", etendue(o)));
                }
            }
            entier(c, ou, "lissage", m.get("lissage"), 0, 60);
        }
        _ => c.err(format!(
            "{ou} : type inconnu (attendu : {})",
            MODIFS.join(", ")
        )),
    }
}

/// Vérifie la scène et la rend normalisée (couleurs linéaires, valeurs par défaut) pour le programme Blender.
fn verifie_scene(s: &Value) -> (Constats, Value) {
    let mut c = Constats::default();
    let mut n = s.clone();
    let Some(obj) = s.as_object() else {
        c.err("la scène doit être un objet JSON".into());
        return (c, n);
    };
    if !obj
        .get("nom")
        .and_then(Value::as_str)
        .is_some_and(|t| !t.trim().is_empty())
    {
        c.err("« nom » du modèle obligatoire".into());
    }
    if let Some(b) = obj.get("budget_triangles") {
        if nombre(Some(b)).is_none_or(|x| x < 1.0) {
            c.err("« budget_triangles » doit être un nombre positif".into());
        }
    }

    // matériaux
    let mut mats = Map::new();
    match obj.get("materiaux") {
        None => {}
        Some(Value::Object(ms)) => {
            for (nom, d) in ms {
                let ou = format!("matériau « {nom} »");
                let Some(col) = d["couleur"].as_str().and_then(couleur_lin) else {
                    c.err(format!("{ou} : « couleur » \"#rrggbb\" obligatoire"));
                    continue;
                };
                let mut m = Map::new();
                m.insert("couleur".into(), col);
                for (k, defaut) in [
                    ("rugosite", 0.5),
                    ("metal", 0.0),
                    ("transmission", 0.0),
                    ("alpha", 1.0),
                ] {
                    m.insert(
                        k.into(),
                        json!(borne(&mut c, &ou, k, d.get(k), 0.0, 1.0, false).unwrap_or(defaut)),
                    );
                }
                for k in ["velours", "sous_surface", "relief"] {
                    if let Some(v) = borne(&mut c, &ou, k, d.get(k), 0.0, 1.0, false) {
                        m.insert(k.into(), json!(v));
                    }
                }
                if let Some(v) = borne(&mut c, &ou, "variation", d.get("variation"), 0.0, 0.6, false) {
                    m.insert("variation".into(), json!(v));
                }
                if let Some(v) = borne(&mut c, &ou, "echelle_motif", d.get("echelle_motif"), 1e-4, 1e3, false) {
                    m.insert("echelle_motif".into(), json!(v));
                }
                match d["motif"].as_str() {
                    None if d.get("motif").is_none() => {}
                    Some(mo @ ("nuages" | "voronoi" | "fibres")) => {
                        m.insert("motif".into(), json!(mo));
                    }
                    _ => c.err(format!("{ou} : « motif » nuages, voronoi ou fibres")),
                }
                if let Some(e) = d.get("emission") {
                    match e.as_str().and_then(couleur_lin) {
                        Some(e) => {
                            m.insert("emission".into(), e);
                            let f = borne(
                                &mut c,
                                &ou,
                                "force_emission",
                                d.get("force_emission"),
                                0.0,
                                1e4,
                                false,
                            );
                            m.insert("force_emission".into(), json!(f.unwrap_or(1.0)));
                        }
                        None => c.err(format!("{ou} : « emission » \"#rrggbb\"")),
                    }
                }
                mats.insert(nom.clone(), Value::Object(m));
            }
        }
        _ => c.err("« materiaux » doit être un objet { nom: {couleur…} }".into()),
    }
    n["materiaux"] = Value::Object(mats.clone());

    // objets
    let objets = obj
        .get("objets")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if objets.is_empty() {
        c.err("« objets » : au moins un objet".into());
    }
    let mut noms = HashSet::new();
    for (i, o) in objets.iter().enumerate() {
        match o["nom"].as_str().filter(|t| !t.trim().is_empty()) {
            Some(t) if !noms.insert(t.to_string()) => {
                c.err(format!("objet « {t} » : nom en double"))
            }
            Some(_) => {}
            None => c.err(format!("objet n°{} : « nom » obligatoire", i + 1)),
        }
    }
    let mut parents: HashMap<String, String> = HashMap::new();
    let mut outils_utilises = HashSet::new();
    let mut fusions: Vec<(String, String)> = Vec::new();
    let mut avec_modele = false;
    for (i, o) in objets.iter().enumerate() {
        let nom = o["nom"].as_str().unwrap_or("?");
        let ou = format!("objet « {nom} »");
        if !o.is_object() {
            c.err(format!("objet n°{} : doit être un objet JSON", i + 1));
            continue;
        }
        let f = o["forme"].as_str().unwrap_or("");
        if !FORMES.contains(&f) {
            c.err(format!(
                "{ou} : « forme » inconnue (attendu : {})",
                FORMES.join(", ")
            ));
            continue;
        }
        verifie_forme(&mut c, &ou, o);
        for (k, n_) in [("position", 3), ("rotation", 3), ("decale", 3)] {
            if o.get(k).is_some() && vecteur(o.get(k), n_).is_none() {
                c.err(format!("{ou} : « {k} » [x, y, z]"));
            }
        }
        match o.get("lisse") {
            None | Some(Value::Bool(_)) => {}
            Some(v) if nombre(Some(v)).is_some_and(|a| (0.0..=180.0).contains(&a)) => {}
            _ => c.err(format!(
                "{ou} : « lisse » true, false ou un angle en degrés (0 à 180)"
            )),
        }
        let outil = o["outil"].as_bool().unwrap_or(false);
        avec_modele |= !outil;
        match o.get("materiau").map(|m| m.as_str()) {
            None if !outil && o["forme"] != "importe" => c.alerte(format!("{ou} : sans matériau, il sortira gris par défaut")),
            None => {}
            Some(Some(m)) if mats.contains_key(m) => {}
            Some(_) => c.err(format!(
                "{ou} : « materiau » doit nommer une entrée de « materiaux »"
            )),
        }
        if o["forme"] == "sections" {
            if let Some(v) = normalise_sections(&mut c, &ou, o) {
                for k in ["sections", "bouchons", "ferme"] {
                    n["objets"][i][k] = v[k].clone();
                }
            }
        }
        if let Some(zs) = o.get("zones") {
            match zs.as_array() {
                Some(zs) if !zs.is_empty() && zs.len() <= 24 => {
                    if o.get("materiau").is_none() {
                        c.err(format!("{ou} : « zones » demande un « materiau » sur lequel peindre"));
                    }
                    let mut sortie = Vec::new();
                    for (j, z) in zs.iter().enumerate() {
                        let ouz = format!("{ou}, zone n°{}", j + 1);
                        let col = z["couleur"].as_str().and_then(couleur_lin);
                        if col.is_none() {
                            c.err(format!("{ouz} : « couleur » en \"#rrggbb\""));
                        }
                        if vecteur(z.get("centre"), 3).is_none() {
                            c.err(format!("{ouz} : « centre » [x, y, z] en coordonnées de la scène"));
                        }
                        let taille = match (nombre(z.get("rayon")), vecteur(z.get("taille"), 3)) {
                            (Some(r), None) if r > 0.0 => Some(vec![r, r, r]),
                            (None, Some(t)) if t.iter().all(|x| *x > 0.0) => Some(t),
                            _ => None,
                        };
                        if taille.is_none() {
                            c.err(format!("{ouz} : « rayon » ou « taille » [x, y, z] (demi-axes en mètres), strictement positifs"));
                        }
                        let douceur = borne(&mut c, &ouz, "douceur", z.get("douceur"), 0.0, 1.0, false).unwrap_or(0.15);
                        let bruit = borne(&mut c, &ouz, "bruit", z.get("bruit"), 0.0, 1.0, false).unwrap_or(0.0);
                        sortie.push(json!({"couleur": col, "centre": z["centre"], "taille": taille,
                            "douceur": douceur, "bruit": bruit}));
                    }
                    n["objets"][i]["zones"] = Value::Array(sortie);
                }
                _ => c.err(format!("{ou} : « zones » : une liste de 1 à 24 zones")),
            }
        }
        if let Some(p) = o.get("parent") {
            match p.as_str() {
                Some(p) if noms.contains(p) && p != nom => {
                    parents.insert(nom.to_string(), p.to_string());
                }
                _ => c.err(format!(
                    "{ou} : « parent » doit nommer un autre objet de la scène"
                )),
            }
        }
        match o.get("modifs") {
            None => {}
            Some(Value::Array(ms)) => {
                for m in ms {
                    verifie_modif(&mut c, &ou, m, o, &noms);
                    if m["type"] == "booleen" {
                        if let Some(t) = m["objet"].as_str() {
                            outils_utilises.insert(t.to_string());
                        }
                    }
                    if m["type"] == "fusion" {
                        for t in m["objets"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                            outils_utilises.insert(t.to_string());
                            fusions.push((ou.clone(), t.to_string()));
                        }
                    }
                }
                let sub: u64 = ms
                    .iter()
                    .filter(|m| m["type"] == "subdivision")
                    .filter_map(|m| m["niveaux"].as_u64())
                    .sum();
                if sub > 4 {
                    c.err(format!("{ou} : {sub} niveaux de subdivision cumulés (4 au plus : le nombre de faces est multiplié par 4 à chaque niveau)"));
                }
            }
            _ => c.err(format!("{ou} : « modifs » doit être une liste")),
        }
        let e = etendue(o);
        if e > 0.0 && !(0.0005..=2000.0).contains(&e) {
            c.alerte(format!(
                "{ou} : {e:.4} m de long ; l'unité est le mètre, vérifie l'échelle"
            ));
        }
    }
    if !objets.is_empty() && !avec_modele {
        c.err("tous les objets sont des outils : rien à exporter".into());
    }
    for o in &objets {
        if o["outil"].as_bool().unwrap_or(false) {
            let nom = o["nom"].as_str().unwrap_or("?");
            if !outils_utilises.contains(nom) {
                c.alerte(format!("outil « {nom} » : aucun booléen ne l'utilise"));
            }
        }
    }
    for (ou, t) in &fusions {
        if objets.iter().any(|o| o["nom"] == t.as_str() && !o["outil"].as_bool().unwrap_or(false)) {
            c.err(format!("{ou}, modif « fusion » : « {t} » doit être un outil (\"outil\": true), sinon il resterait visible en double"));
        }
    }
    for depart in parents.keys() {
        let (mut cur, mut vus) = (depart.clone(), HashSet::new());
        while let Some(p) = parents.get(&cur) {
            if !vus.insert(cur.clone()) {
                c.err(format!("objet « {depart} » : boucle de parents"));
                break;
            }
            cur = p.clone();
        }
    }

    // lumières (facultatives : sans elles, éclairage studio trois points calé sur le modèle)
    if let Some(ls) = obj.get("lumieres") {
        match ls.as_array() {
            Some(ls) => {
                let mut sortie = Vec::new();
                for (i, l) in ls.iter().enumerate() {
                    let ou = format!("lumière n°{}", i + 1);
                    let mut l2 = l.clone();
                    if !l["type"].as_str().is_some_and(|t| LUMIERES.contains(&t)) {
                        c.err(format!("{ou} : « type » parmi {}", LUMIERES.join(", ")));
                    }
                    borne(&mut c, &ou, "puissance", l.get("puissance"), 0.0, 1e7, true);
                    for k in ["position", "rotation", "cible"] {
                        if l.get(k).is_some() && vecteur(l.get(k), 3).is_none() {
                            c.err(format!("{ou} : « {k} » [x, y, z]"));
                        }
                    }
                    borne(&mut c, &ou, "taille", l.get("taille"), 0.0, 1e4, false);
                    if let Some(col) = l.get("couleur") {
                        match col.as_str().and_then(couleur_lin) {
                            Some(v) => l2["couleur"] = v,
                            None => c.err(format!("{ou} : « couleur » \"#rrggbb\"")),
                        }
                    }
                    sortie.push(l2);
                }
                n["lumieres"] = Value::Array(sortie);
            }
            None => c.err("« lumieres » doit être une liste".into()),
        }
    }

    // rendu
    let r = obj.get("rendu").cloned().unwrap_or(json!({}));
    let fond = r["fond"].as_str().unwrap_or("#e9e9ec");
    let amb = r["ambiance"].as_str().unwrap_or("#5c6069");
    match (couleur_srgb(fond), couleur_lin(fond), couleur_lin(amb)) {
        (Some(fs), Some(fl), Some(al)) => {
            n["rendu"] = json!({"fond": fl, "fond_srgb": fs, "ambiance": al,
                "sol": r["sol"].as_bool().unwrap_or(false),
                "studio": r["studio"].as_bool().unwrap_or(true),
                "contour": r["contour"].as_bool().unwrap_or(false),
                "exposition": nombre(r.get("exposition")).unwrap_or(0.0),
                "tonalite": r["tonalite"].as_str().unwrap_or("fidele")});
            if r.get("exposition").is_some()
                && !nombre(r.get("exposition")).is_some_and(|x| (-4.0..=4.0).contains(&x))
            {
                c.err("« rendu » : « exposition » entre -4 et 4 (en diaphragmes)".into());
            }
            if r.get("tonalite").is_some()
                && !matches!(r["tonalite"].as_str(), Some("fidele" | "cinema"))
            {
                c.err("« rendu » : « tonalite » \"fidele\" ou \"cinema\"".into());
            }
            match r.get("gros_plans").map(Value::as_array) {
                None => n["rendu"]["gros_plans"] = json!([]),
                Some(Some(gs)) if gs.len() <= 6 => {
                    let mut sortie = Vec::new();
                    for (j, g) in gs.iter().enumerate() {
                        let oug = format!("« rendu », gros plan n°{}", j + 1);
                        if vecteur(g.get("centre"), 3).is_none() {
                            c.err(format!("{oug} : « centre » [x, y, z] du point à regarder"));
                        }
                        let t = borne(&mut c, &oug, "taille", g.get("taille"), 1e-4, 1e6, true);
                        let az = borne(&mut c, &oug, "azimut", g.get("azimut"), -360.0, 360.0, false).unwrap_or(0.0);
                        let el = borne(&mut c, &oug, "elevation", g.get("elevation"), -89.0, 89.0, false).unwrap_or(4.0);
                        sortie.push(json!({"centre": g["centre"], "taille": t, "azimut": az, "elevation": el}));
                    }
                    n["rendu"]["gros_plans"] = Value::Array(sortie);
                }
                Some(_) => c.err("« rendu » : « gros_plans » : une liste de 0 à 6 {centre, taille, azimut?, elevation?}".into()),
            }
            match r.get("angle_reference") {
                None => {}
                Some(a) => match vecteur(Some(a), 2) {
                    Some(v) if (-360.0..=360.0).contains(&v[0]) && (-89.0..=89.0).contains(&v[1]) => {
                        n["rendu"]["angle_reference"] = json!(v)
                    }
                    _ => c.err("« rendu » : « angle_reference » [azimut, elevation] en degrés (elevation de -89 à 89)".into()),
                },
            }
            for k in ["sol", "studio", "contour"] {
                if r.get(k).is_some_and(|v| !v.is_boolean()) {
                    c.err(format!("« rendu » : « {k} » true ou false"));
                }
            }
        }
        _ => c.err("« rendu » : « fond » et « ambiance » en \"#rrggbb\"".into()),
    }

    // cotes attendues
    if let Some(ct) = obj.get("cotes") {
        let ok = ct.as_object().is_some_and(|m| {
            m.iter().all(|(k, v)| match k.as_str() {
                "x" | "y" | "z" => nombre(Some(v)).is_some_and(|x| x > 0.0),
                "tolerance" => nombre(Some(v)).is_some_and(|x| x > 0.0 && x < 1.0),
                _ => false,
            })
        });
        if !ok {
            c.err(
                "« cotes » : { x?, y?, z? en mètres, tolerance? entre 0 et 1 (0.1 = ±10 %) }"
                    .into(),
            );
        }
    }
    verifie_squelette(&mut c, obj.get("squelette"), &objets, &mut n);
    (c, n)
}

const OS_HUMANOIDE: [&str; 11] = [
    "bassin", "torse", "tete", "bras_haut.G", "bras_bas.G", "bras_haut.D", "bras_bas.D",
    "cuisse.G", "jambe.G", "cuisse.D", "jambe.D",
];
const OS_QUADRUPEDE: [&str; 13] = [
    "bassin", "torse", "cou", "tete", "queue", "patte_av_haut.G", "patte_av_bas.G", "patte_av_haut.D",
    "patte_av_bas.D", "patte_ar_haut.G", "patte_ar_bas.G", "patte_ar_haut.D", "patte_ar_bas.D",
];

/// Squelette « bancal » de prototype : un modèle d'os placé tout seul sur le personnage (humanoide, quadrupede),
/// complété ou remplacé par des os donnés à la main ; chaque objet suit un os (attache rigide) ou se pèse tout
/// seul (« auto », pour un maillage d'un seul tenant). Normalisé en {modele, os, animations, pose_test}.
fn verifie_squelette(c: &mut Constats, sq: Option<&Value>, objets: &[Value], n: &mut Value) {
    let ou = "« squelette »";
    let Some(sq) = sq else {
        for o in objets {
            if o.get("os").is_some() {
                c.err(format!("objet « {} » : « os » sans « squelette » dans la scène", o["nom"].as_str().unwrap_or("?")));
            }
        }
        return;
    };
    let d = match sq {
        Value::String(m) => json!({"modele": m}),
        Value::Object(_) => sq.clone(),
        _ => {
            c.err(format!("{ou} : \"humanoide\", \"quadrupede\" ou {{ modele?, os?, animations?, pose_test? }}"));
            return;
        }
    };
    let mut noms: Vec<String> = Vec::new();
    let modele = match d.get("modele").map(Value::as_str) {
        None => None,
        Some(Some(m @ ("humanoide" | "quadrupede"))) => {
            let l: &[&str] = if m == "humanoide" { &OS_HUMANOIDE } else { &OS_QUADRUPEDE };
            noms.extend(l.iter().map(|x| x.to_string()));
            Some(m)
        }
        _ => {
            c.err(format!("{ou} : « modele » humanoide ou quadrupede"));
            None
        }
    };
    let mut os = Vec::new();
    match d.get("os") {
        None => {}
        Some(Value::Array(l)) if l.len() <= 64 => {
            let mut vus = HashSet::new();
            for (j, b) in l.iter().enumerate() {
                let oub = format!("{ou}, os n°{}", j + 1);
                let Some(nom) = b["nom"].as_str().filter(|t| !t.trim().is_empty()) else {
                    c.err(format!("{oub} : « nom » obligatoire"));
                    continue;
                };
                if !vus.insert(nom.to_string()) {
                    c.err(format!("{oub} : « {nom} » en double"));
                }
                let (t, q) = (vecteur(b.get("tete"), 3), vecteur(b.get("queue"), 3));
                match (&t, &q) {
                    (Some(t), Some(q)) if t.iter().zip(q).map(|(a, b)| (a - b).powi(2)).sum::<f64>().sqrt() >= 1e-4 => {}
                    _ => c.err(format!("{oub} : « tete » et « queue » [x, y, z] distinctes (en mètres)")),
                }
                if !noms.iter().any(|x| x == nom) {
                    noms.push(nom.to_string());
                }
                let mut e = json!({"nom": nom, "tete": t, "queue": q});
                if let Some(p) = b.get("parent") {
                    e["parent"] = p.clone();
                }
                os.push(e);
            }
            for e in &os {
                if let Some(p) = e.get("parent") {
                    if !p.as_str().is_some_and(|p| noms.iter().any(|x| x == p) && p != e["nom"]) {
                        c.err(format!("{ou}, os « {} » : « parent » doit nommer un autre os", e["nom"].as_str().unwrap_or("?")));
                    }
                }
            }
            let parents: HashMap<&str, &str> = os
                .iter()
                .filter_map(|e| Some((e["nom"].as_str()?, e["parent"].as_str()?)))
                .collect();
            for depart in parents.keys() {
                let (mut cur, mut vus) = (*depart, HashSet::new());
                while let Some(p) = parents.get(cur) {
                    if !vus.insert(cur) {
                        c.err(format!("{ou}, os « {depart} » : boucle de parents"));
                        break;
                    }
                    cur = p;
                }
            }
        }
        _ => c.err(format!("{ou} : « os » : une liste de 1 à 64 os {{ nom, tete, queue, parent? }}")),
    }
    if noms.is_empty() {
        c.err(format!("{ou} : aucun os (donner « modele » ou « os »)"));
    }
    let mut drapeau = |k: &str| match d.get(k) {
        None => true,
        Some(Value::Bool(b)) => *b,
        _ => {
            c.err(format!("{ou} : « {k} » true ou false"));
            true
        }
    };
    let (animations, pose_test) = (drapeau("animations"), drapeau("pose_test"));
    for (k, _) in d.as_object().into_iter().flatten() {
        if !["modele", "os", "animations", "pose_test"].contains(&k.as_str()) {
            c.err(format!("{ou} : clé « {k} » inconnue (modele, os, animations, pose_test)"));
        }
    }
    for (i, o) in objets.iter().enumerate() {
        let Some(b) = o.get("os") else { continue };
        let ouo = format!("objet « {} »", o["nom"].as_str().unwrap_or("?"));
        if o["outil"].as_bool().unwrap_or(false) {
            c.err(format!("{ouo} : un outil ne suit pas d'os"));
        }
        match b.as_str() {
            Some("auto") => {}
            Some(b) if noms.iter().any(|x| x == b) => {}
            _ => c.err(format!("{ouo} : « os » \"auto\" ou le nom d'un os ({})", noms.join(", "))),
        }
        n["objets"][i]["os"] = b.clone();
    }
    n["squelette"] = json!({"modele": modele, "os": os, "animations": animations, "pose_test": pose_test});
}

fn lit_json(chemin: &Path) -> R<Value> {
    let t = fs::read_to_string(chemin).map_err(|e| Usage(format!("{} : {e}", chemin.display())))?;
    serde_json::from_str(&t)
        .map_err(|e| Usage(format!("{} : JSON invalide ({e})", chemin.display())))
}

fn affiche_constats(c: &Constats) {
    for e in &c.erreurs {
        println!("ERREUR {e}");
    }
    for a in &c.alertes {
        println!("ALERTE {a}");
    }
}

fn cmd_verifie(a: &Args) -> R<u8> {
    let s = lit_json(&a.position(0)?)?;
    let (c, _) = verifie_scene(&s);
    affiche_constats(&c);
    let n = s["objets"].as_array().map_or(0, Vec::len);
    if c.erreurs.is_empty() {
        println!(
            "scène conforme : {n} objet(s), {} alerte(s)",
            c.alertes.len()
        );
        Ok(0)
    } else {
        println!("scène refusée : {} erreur(s)", c.erreurs.len());
        Ok(2)
    }
}

fn liste(a: &Args, k: &str, defaut: &[&str], permis: &[&str]) -> R<Vec<String>> {
    let v: Vec<String> = match a.option(k) {
        None => defaut.iter().map(|s| s.to_string()).collect(),
        Some("") => Vec::new(),
        Some(t) => t
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect(),
    };
    if let Some(x) = v.iter().find(|x| !permis.contains(&x.as_str())) {
        return usage(format!(
            "--{k} : « {x} » inconnu (attendu : {})",
            permis.join(", ")
        ));
    }
    let mut vus = HashSet::new();
    Ok(v.into_iter().filter(|x| vus.insert(x.clone())).collect())
}

fn absolu(p: &Path) -> R<PathBuf> {
    if p.is_absolute() {
        Ok(p.to_path_buf())
    } else {
        Ok(std::env::current_dir()
            .map_err(|e| Usage(e.to_string()))?
            .join(p))
    }
}

fn blender() -> String {
    std::env::var("FORGE_BLENDER")
        .ok()
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "blender".into())
}

/// Défauts du modèle construit, lus dans le rapport de Blender.
fn controle_rapport(scene: &Value, rap: &Value) -> Vec<String> {
    let mut d = Vec::new();
    let budget = nombre(scene.get("budget_triangles")).unwrap_or(BUDGET_DEFAUT);
    let tri = nombre(rap.get("triangles")).unwrap_or(0.0);
    if tri > budget {
        d.push(format!(
            "{tri} triangles pour un budget de {budget} : décimer, baisser segments ou subdivision"
        ));
    }
    let imprimable = scene["imprimable"].as_bool().unwrap_or(false);
    for o in rap["objets"].as_array().into_iter().flatten() {
        let nom = o["nom"].as_str().unwrap_or("?");
        if o["triangles"].as_u64() == Some(0) {
            d.push(format!(
                "objet « {nom} » vide après construction (booléen qui enlève tout ? profil plat ?)"
            ));
        }
        let ouverts = o["aretes_non_manifold"].as_u64().unwrap_or(0);
        if imprimable && ouverts > 0 {
            d.push(format!("objet « {nom} » : {ouverts} arête(s) ouvertes ou non manifold, non imprimable (souder, remailler)"));
        }
        let plates = o["faces_degenerees"].as_u64().unwrap_or(0);
        if plates > 0 {
            d.push(format!(
                "objet « {nom} » : {plates} face(s) d'aire nulle (souder ou corriger le profil)"
            ));
        }
    }
    if let (Some(ct), Some(dims)) = (scene.get("cotes"), vecteur(rap.get("dimensions"), 3)) {
        let tol = nombre(ct.get("tolerance")).unwrap_or(TOLERANCE_COTES);
        for (i, k) in ["x", "y", "z"].iter().enumerate() {
            if let Some(attendu) = nombre(ct.get(*k)) {
                let ecart = (dims[i] - attendu) / attendu;
                if ecart.abs() > tol {
                    d.push(format!("cote {k} : {:.3} m mesurés pour {attendu} m attendus ({:+.0} %, tolérance ±{:.0} %)", dims[i], ecart * 100.0, tol * 100.0));
                }
            }
        }
    }
    d
}

fn cmd_construit(a: &Args) -> R<u8> {
    let s = lit_json(&a.position(0)?)?;
    let (c, mut n) = verifie_scene(&s);
    affiche_constats(&c);
    if !c.erreurs.is_empty() {
        println!(
            "scène refusée : {} erreur(s), Blender non lancé",
            c.erreurs.len()
        );
        return Ok(2);
    }
    let sortie =
        absolu(Path::new(a.option("sortie").ok_or_else(|| {
            Usage("--sortie <dossier> obligatoire".into())
        })?))?;
    let formats = liste(a, "formats", &["glb"], &FORMATS)?;
    let vues = if a.drapeau("sans-rendu") {
        Vec::new()
    } else {
        liste(
            a,
            "vues",
            &["trois-quarts", "face", "profil", "dessus"],
            &VUES,
        )?
    };
    let moteur = a.option("moteur").unwrap_or("eevee");
    if !["eevee", "cycles", "apercu"].contains(&moteur) {
        return usage("--moteur eevee, cycles ou apercu");
    }
    let taille = a.entier("taille", 768, 64, 4096)?;
    let echantillons = a.entier("echantillons", 64, 1, 4096)?;
    let reference = match a.option("reference") {
        Some(r) => {
            let p = absolu(Path::new(r))?;
            if !p.is_file() {
                return usage(format!("--reference : {} introuvable", p.display()));
            }
            Some(p.display().to_string())
        }
        None => None,
    };
    if let Some(t) = a.option("angle-reference") {
        let v: Vec<f64> = t.split(',').filter_map(|x| x.trim().parse().ok()).collect();
        if v.len() != 2 || !(-360.0..=360.0).contains(&v[0]) || !(-89.0..=89.0).contains(&v[1]) {
            return usage("--angle-reference azimut,elevation en degrés (ex. 20,10 ; elevation de -89 à 89)");
        }
        n["rendu"]["angle_reference"] = json!(v);
    }
    let dossier_scene = absolu(&a.position(0)?)?
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_default();
    for o in n["objets"].as_array_mut().into_iter().flatten() {
        if o["forme"] == "importe" {
            let p = dossier_scene.join(o["fichier"].as_str().unwrap_or(""));
            if !p.is_file() {
                return usage(format!("fichier à importer introuvable : {}", p.display()));
            }
            o["fichier"] = json!(p.display().to_string());
        }
    }
    let base = base_fichier(s["nom"].as_str().unwrap_or(""));

    fs::create_dir_all(&sortie).map_err(|e| Usage(format!("{} : {e}", sortie.display())))?;
    let sortie =
        fs::canonicalize(&sortie).map_err(|e| Usage(format!("{} : {e}", sortie.display())))?;
    n["_forge"] = json!({"sortie": sortie.display().to_string(), "base": base, "formats": formats, "vues": vues,
                         "moteur": moteur, "taille": taille, "echantillons": echantillons, "reference": reference});
    let travail = dossier_prive().map_err(|e| Usage(format!("dossier de travail : {e}")))?;
    let (prog, scene) = (travail.join("forge_blender.py"), travail.join("scene.json"));
    ecrit_neuf(&prog, PROGRAMME_BLENDER).map_err(|e| Usage(e.to_string()))?;
    ecrit_neuf(&scene, &serde_json::to_string(&n).unwrap_or_default())
        .map_err(|e| Usage(e.to_string()))?;
    let rapport = sortie.join(format!("{base}-rapport.json"));
    let _ = fs::remove_file(&rapport);

    let exe = blender();
    let sortie_blender = Command::new(&exe)
        .args([
            "-b",
            "--factory-startup",
            "--offline-mode",
            "--python-exit-code",
            "1",
            "--python",
        ])
        .arg(&prog)
        .arg("--")
        .arg(&scene)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output();
    let _ = fs::remove_dir_all(&travail);
    let out = sortie_blender.map_err(|e| {
        Usage(format!(
            "Blender introuvable ({exe}) : {e} ; installer Blender 4.2+ ou régler FORGE_BLENDER"
        ))
    })?;
    let journal = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    if !out.status.success() || !rapport.is_file() {
        let lignes: Vec<&str> = journal.lines().filter(|l| !l.trim().is_empty()).collect();
        eprintln!("Blender a échoué ({}). Fin du journal :", out.status);
        for l in &lignes[lignes.len().saturating_sub(25)..] {
            eprintln!("  {l}");
        }
        return Ok(2);
    }
    let rap = lit_json(&rapport)?;
    let dims = vecteur(rap.get("dimensions"), 3).unwrap_or(vec![0.0; 3]);
    let budget = nombre(s.get("budget_triangles")).unwrap_or(BUDGET_DEFAUT);
    println!(
        "modèle « {} » : {} objet(s), {} triangles (budget {budget}), {:.3} × {:.3} × {:.3} m, Blender {}, rendu {}",
        s["nom"].as_str().unwrap_or(""),
        rap["objets"].as_array().map_or(0, Vec::len),
        rap["triangles"],
        dims[0],
        dims[1],
        dims[2],
        rap["blender"].as_str().unwrap_or("?"),
        rap["moteur"].as_str().unwrap_or("?")
    );
    for f in rap["fichiers"]
        .as_array()
        .into_iter()
        .flatten()
        .chain(rap["vues"].as_array().into_iter().flatten())
    {
        println!("  {}", f.as_str().unwrap_or(""));
    }
    if let Some(p) = rap["planche"].as_str() {
        println!("  planche : {p}");
    }
    let mut lourds: Vec<(&str, u64)> = rap["objets"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|o| (o["nom"].as_str().unwrap_or("?"), o["triangles"].as_u64().unwrap_or(0)))
        .collect();
    if lourds.len() > 1 {
        lourds.sort_by(|a, b| b.1.cmp(&a.1));
        let total = nombre(rap.get("triangles")).unwrap_or(1.0).max(1.0);
        let l: Vec<String> = lourds
            .iter()
            .take(10)
            .map(|(nm, t)| format!("{nm} {t} ({:.0} %)", *t as f64 * 100.0 / total))
            .collect();
        println!("  triangles par objet (les plus lourds) : {}", l.join(", "));
    }
    println!("  rapport : {}", rapport.display());
    let defauts = controle_rapport(&s, &rap);
    for d in &defauts {
        println!("DÉFAUT {d}");
    }
    if defauts.is_empty() {
        println!("modèle conforme");
        Ok(0)
    } else {
        println!("modèle à reprendre : {} défaut(s)", defauts.len());
        Ok(1)
    }
}

struct Args {
    positions: Vec<String>,
    options: HashMap<String, String>,
    drapeaux: HashSet<String>,
}

impl Args {
    fn position(&self, i: usize) -> R<PathBuf> {
        self.positions
            .get(i)
            .map(PathBuf::from)
            .ok_or_else(|| Usage("fichier manquant (--help)".into()))
    }
    fn option(&self, k: &str) -> Option<&str> {
        self.options.get(k).map(String::as_str)
    }
    fn drapeau(&self, k: &str) -> bool {
        self.drapeaux.contains(k)
    }
    fn entier(&self, k: &str, defaut: u64, min: u64, max: u64) -> R<u64> {
        match self.option(k) {
            None => Ok(defaut),
            Some(v) => v
                .parse()
                .ok()
                .filter(|n| (min..=max).contains(n))
                .ok_or_else(|| Usage(format!("--{k} : entier entre {min} et {max}"))),
        }
    }
}

fn lance() -> R<u8> {
    let mut it = std::env::args().skip(1);
    let cmd = it.next().unwrap_or_default();
    let (n_pos, options, drapeaux): (usize, &[&str], &[&str]) = match cmd.as_str() {
        "verifie" => (1, &[], &[]),
        "construit" => (
            1,
            &[
                "sortie",
                "formats",
                "vues",
                "moteur",
                "taille",
                "echantillons",
                "reference",
                "angle-reference",
            ],
            &["sans-rendu"],
        ),
        "meshy" => (
            1,
            &[
                "sortie",
                "nom",
                "hauteur",
                "budget",
                "modele",
                "polygones",
                "pose",
                "reprend",
                "formats",
                "vues",
                "moteur",
                "taille",
                "echantillons",
                "angle-reference",
            ],
            &["sans-texture"],
        ),
        "cao" => (
            1,
            &["sortie", "formats", "vues", "moteur", "taille", "echantillons"],
            &["sans-rendu"],
        ),
        "script" => (0, &[], &[]),
        _ => return usage("commande attendue : verifie, construit, meshy, cao ou script (--help)"),
    };
    let mut a = Args {
        positions: Vec::new(),
        options: HashMap::new(),
        drapeaux: HashSet::new(),
    };
    while let Some(x) = it.next() {
        match x.strip_prefix("--") {
            Some(k) if drapeaux.contains(&k) => {
                a.drapeaux.insert(k.into());
            }
            Some(k) => {
                let (k, v) = match k.split_once('=') {
                    Some((k, v)) => (k.to_string(), v.to_string()),
                    None => (
                        k.to_string(),
                        it.next()
                            .ok_or_else(|| Usage(format!("--{k} attend une valeur")))?,
                    ),
                };
                if !options.contains(&k.as_str()) {
                    return usage(format!("option inconnue pour {cmd} : --{k}"));
                }
                a.options.insert(k, v);
            }
            None => a.positions.push(x),
        }
    }
    if a.positions.len() != n_pos {
        return usage(format!("{cmd} attend {n_pos} fichier(s) (--help)"));
    }
    match cmd.as_str() {
        "verifie" => cmd_verifie(&a),
        "construit" => cmd_construit(&a),
        "meshy" => meshy::cmd_meshy(&a),
        "cao" => cao::cmd_cao(&a),
        _ => {
            print!("{PROGRAMME_BLENDER}");
            Ok(0)
        }
    }
}

fn main() -> ExitCode {
    if std::env::args().skip(1).any(|a| a == "-h" || a == "--help") || std::env::args().len() == 1 {
        println!("{AIDE}");
        return ExitCode::SUCCESS;
    }
    match lance() {
        Ok(code) => ExitCode::from(code),
        Err(Usage(m)) => {
            eprintln!("refusé : {m}");
            ExitCode::from(2)
        }
    }
}

/// Dossier de travail privé : nom imprévisible, créé d'un coup (échec s'il existe déjà, jamais réutilisé) et
/// réservé à l'utilisateur (0700). Le programme donné à Blender ne peut donc pas être remplacé par un autre compte.
fn dossier_prive() -> std::io::Result<PathBuf> {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let base = std::env::temp_dir();
    let mut derniere = None;
    for essai in 0..16u32 {
        let mut h = RandomState::new().build_hasher();
        h.write_u32(essai);
        h.write_u32(std::process::id());
        if let Ok(t) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
            h.write_u128(t.as_nanos());
        }
        let d = base.join(format!("forge-{:016x}", h.finish()));
        let mut b = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            b.mode(0o700);
        }
        match b.create(&d) {
            Ok(()) => return Ok(d),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => derniere = Some(e),
            Err(e) => return Err(e),
        }
    }
    Err(derniere.unwrap_or_else(|| std::io::Error::other("aucun nom libre")))
}

/// Écrit un fichier qui ne doit pas exister encore (create_new : ni lien suivi ni fichier remplacé), en 0600.
fn ecrit_neuf(chemin: &Path, contenu: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut o = fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o.open(chemin)?.write_all(contenu.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(objets: Value) -> Value {
        json!({"nom": "Test", "materiaux": {"bois": {"couleur": "#8b5a2b"}}, "objets": objets})
    }

    #[test]
    fn couleurs_et_noms() {
        assert_eq!(couleur_srgb("#fff"), Some([1.0, 1.0, 1.0]));
        assert!(couleur_srgb("#12345").is_none() && couleur_srgb("rouge").is_none());
        assert!((lineaire(0.5) - 0.214).abs() < 1e-3);
        assert_eq!(base_fichier("Chaise d'été n°2 !"), "chaise-d-ete-n-2");
        assert_eq!(base_fichier("///"), "modele");
    }

    #[test]
    fn squelette() {
        let cube = |nom: &str, os: Value| {
            let mut o = json!({"nom": nom, "forme": "cube", "taille": [1, 1, 1], "materiau": "bois"});
            if !os.is_null() {
                o["os"] = os;
            }
            o
        };
        let mut s = scene(json!([cube("corps", Value::Null), cube("bras", json!("bras_haut.G")), cube("cape", json!("auto"))]));
        s["squelette"] = json!("humanoide");
        let (c, n) = verifie_scene(&s);
        assert!(c.erreurs.is_empty(), "{:?}", c.erreurs);
        assert_eq!(n["squelette"], json!({"modele": "humanoide", "os": [], "animations": true, "pose_test": true}));
        // os donnés à la main, branchés sur le modèle ; animations coupées
        s["squelette"] = json!({"modele": "quadrupede", "animations": false, "os": [
            {"nom": "oreille", "tete": [0, 0, 1], "queue": [0, 0, 1.1], "parent": "tete"}]});
        s["objets"][1]["os"] = json!("oreille");
        let (c, n) = verifie_scene(&s);
        assert!(c.erreurs.is_empty(), "{:?}", c.erreurs);
        assert_eq!(n["squelette"]["animations"], false);
        // erreurs : modèle inconnu, os inconnu, os sans longueur, parent absent, boucle, clé inconnue, os sans squelette
        s["squelette"] = json!({"modele": "dragon", "couleur": 1, "os": [
            {"nom": "a", "tete": [0, 0, 0], "queue": [0, 0, 0]},
            {"nom": "b", "tete": [0, 0, 0], "queue": [0, 0, 1], "parent": "c"},
            {"nom": "c", "tete": [0, 0, 0], "queue": [0, 0, 1], "parent": "b"},
            {"nom": "d", "tete": [0, 0, 0], "queue": [0, 0, 1], "parent": "zz"}]});
        let (c, _) = verifie_scene(&s);
        let e = c.erreurs.join(" | ");
        for attendu in ["« modele »", "nom d'un os", "distinctes", "boucle", "« couleur » inconnue", "« parent » doit nommer"] {
            assert!(e.contains(attendu), "{attendu} absent de : {e}");
        }
        let mut s = scene(json!([cube("corps", json!("torse"))]));
        let (c, _) = verifie_scene(&s);
        assert!(c.erreurs.iter().any(|x| x.contains("sans « squelette »")), "{:?}", c.erreurs);
        s["squelette"] = json!(3);
        assert!(!verifie_scene(&s).0.erreurs.is_empty());
    }

    #[test]
    fn scene_minimale_conforme() {
        let (c, n) = verifie_scene(&scene(
            json!([{"nom": "a", "forme": "cube", "taille": [1, 1, 1], "materiau": "bois"}]),
        ));
        assert!(c.erreurs.is_empty(), "{:?}", c.erreurs);
        assert_eq!(n["materiaux"]["bois"]["rugosite"], 0.5);
        assert_eq!(n["rendu"]["sol"], false);
        assert_eq!(n["rendu"]["tonalite"], "fidele");
        assert_eq!(n["rendu"]["exposition"], 0.0);
    }

    #[test]
    fn sections_sculpte_et_prises() {
        let mut ok = scene(json!([
            {"nom": "torse", "forme": "sections", "materiau": "bois", "bouchons": ["plat", "rond"],
             "sections": [{"z": 0, "rx": 0.2, "ry": 0.15}, {"z": 0.3, "rx": 0.25, "ry_avant": 0.2, "ry_arriere": 0.12, "exposant": 2.5},
                          {"centre": [0, 0.02, 0.6], "rx": 0.1}],
             "modifs": [{"type": "subdivision", "niveaux": 1},
                        {"type": "sculpte", "coups": [{"centre": [0.1, -0.2, 0.3], "rayon": 0.05, "force": 0.01, "mode": "creuse", "miroir": true},
                                                      {"centre": [0, -0.2, 0.3], "rayon": 0.05, "force": 0.02, "mode": "tire", "direction": [0, -1, 0]}]}]}
        ]));
        ok["rendu"] = json!({"gros_plans": [{"centre": [0, -0.2, 0.5], "taille": 0.3}], "angle_reference": [20, 10]});
        let (c, n) = verifie_scene(&ok);
        assert!(c.erreurs.is_empty(), "{:?}", c.erreurs);
        let s0 = &n["objets"][0]["sections"];
        assert_eq!(s0[0]["centre"], json!([0.0, 0.0, 0.0]));
        assert_eq!(s0[1]["ryb"], 0.12);
        assert_eq!(s0[2]["ryf"], 0.1);
        assert_eq!(n["objets"][0]["bouchons"], json!(["plat", "rond"]));
        assert_eq!(n["rendu"]["gros_plans"][0]["elevation"], 4.0);
        assert!((etendue(&ok["objets"][0]) - 1.1).abs() < 1e-9);
        let mut mauvais = scene(json!([
            {"nom": "a", "forme": "sections", "materiau": "bois", "ferme": true, "bouchons": "carre", "orientation": "oblique",
             "sections": [{"z": 0, "rx": 0.2}, {"rx": 0.1}]},
            {"nom": "b", "forme": "cube", "taille": [1, 1, 1],
             "modifs": [{"type": "sculpte", "coups": [{"centre": [0, 0], "rayon": 0, "force": 2, "mode": "pince"},
                                                      {"centre": [0, 0, 0], "rayon": 1, "force": 1, "mode": "tire"}]}]}
        ]));
        mauvais["rendu"] = json!({"gros_plans": [{"centre": [0, 0, 0]}], "angle_reference": [0, 95]});
        let (c, _) = verifie_scene(&mauvais);
        // sections : trop peu pour un anneau (les sections ne sont alors pas détaillées), bouchons, orientation ;
        // sculpte : centre, rayon, force de pince, direction de tire ; rendu : taille du gros plan, angle
        assert_eq!(c.erreurs.len(), 9, "{:?}", c.erreurs);
    }

    #[test]
    fn meche_et_zones() {
        let ok = scene(json!([
            {"nom": "a", "forme": "meche", "materiau": "bois", "chemin": [[0, 0, 0], [0, 0, 0.1], [0.02, 0, 0.2]],
             "rayons": [0.02, 0.01, 0], "aplati": 0.4, "haut": [0, 1, 0],
             "zones": [{"couleur": "#ffffff", "centre": [0, 0, 0.2], "rayon": 0.05, "bruit": 0.3}]}
        ]));
        let (c, n) = verifie_scene(&ok);
        assert!(c.erreurs.is_empty(), "{:?}", c.erreurs);
        assert_eq!(n["objets"][0]["zones"][0]["taille"], json!([0.05, 0.05, 0.05]));
        assert_eq!(n["objets"][0]["zones"][0]["douceur"], 0.15);
        let mauvais = scene(json!([
            {"nom": "a", "forme": "meche", "materiau": "bois", "chemin": [[0, 0, 0], [0, 0, 1], [0, 0, 2]],
             "rayons": [0.1, 0.1, 0.1, 0.1], "aplati": 0, "haut": [0, 0, 0]},
            {"nom": "b", "forme": "cube", "taille": [1, 1, 1],
             "zones": [{"couleur": "blanc", "centre": [0, 0], "rayon": -1, "douceur": 2}]}
        ]));
        let (c, _) = verifie_scene(&mauvais);
        assert_eq!(c.erreurs.len(), 8, "{:?}", c.erreurs);
    }

    #[test]
    fn rendu_tonalite_et_exposition() {
        let objets = json!([{"nom": "a", "forme": "cube", "taille": [1, 1, 1], "materiau": "bois"}]);
        let mut s = scene(objets.clone());
        s["rendu"] = json!({"tonalite": "cinema", "exposition": -0.5});
        let (c, n) = verifie_scene(&s);
        assert!(c.erreurs.is_empty(), "{:?}", c.erreurs);
        assert_eq!(n["rendu"]["tonalite"], "cinema");
        assert_eq!(n["rendu"]["exposition"], -0.5);
        let mut s = scene(objets);
        s["rendu"] = json!({"tonalite": "agx", "exposition": 9});
        let (c, _) = verifie_scene(&s);
        assert_eq!(c.erreurs.len(), 2, "{:?}", c.erreurs);
    }

    #[test]
    fn erreurs_detectees() {
        let s = scene(json!([
            {"nom": "a", "forme": "cube", "taille": [1, 0, 1], "materiau": "verre"},
            {"nom": "a", "forme": "pyramide"},
            {"nom": "b", "forme": "profil", "points": [[0, 0], [1, 0], [2, 0]], "profondeur": 0.1},
            {"nom": "c", "forme": "sphere", "taille": [1, 1, 1], "modifs": [{"type": "subdivision", "niveaux": 3}, {"type": "subdivision", "niveaux": 2}]},
            {"nom": "d", "forme": "cube", "taille": [1, 1, 1], "modifs": [{"type": "booleen", "operation": "difference", "objet": "d"}]},
            {"nom": "e", "forme": "cube", "taille": [1, 1, 1], "modifs": [{"type": "remaillage", "taille": 0.0001}]},
            {"nom": "f", "forme": "maillage", "sommets": [[0, 0, 0], [1, 0, 0], [0, 1, 0]], "faces": [[0, 1, 5]]}
        ]));
        let (c, _) = verifie_scene(&s);
        let tout = c.erreurs.join("\n");
        for attendu in [
            "taille",
            "materiau",
            "nom en double",
            "forme",
            "surface non nulle",
            "subdivision cumulés",
            "lui-même",
            "400 voxels",
            "indices",
        ] {
            assert!(
                tout.contains(attendu),
                "manque « {attendu} » dans :\n{tout}"
            );
        }
    }

    #[test]
    fn boucle_de_parents_et_outils() {
        let s = scene(json!([
            {"nom": "a", "forme": "cube", "taille": [1, 1, 1], "parent": "b", "materiau": "bois"},
            {"nom": "b", "forme": "cube", "taille": [1, 1, 1], "parent": "a", "materiau": "bois"},
            {"nom": "t", "forme": "cylindre", "taille": [0.2, 0.2, 2], "outil": true}
        ]));
        let (c, _) = verifie_scene(&s);
        assert!(c.erreurs.iter().any(|e| e.contains("boucle")));
        assert!(c.alertes.iter().any(|e| e.contains("aucun booléen")));
    }

    #[test]
    fn controle_du_rapport() {
        let s =
            json!({"nom": "x", "budget_triangles": 100, "imprimable": true, "cotes": {"z": 1.0}});
        let rap = json!({"triangles": 150, "dimensions": [1, 1, 1.2],
            "objets": [{"nom": "a", "triangles": 150, "aretes_non_manifold": 3, "faces_degenerees": 0}]});
        let d = controle_rapport(&s, &rap).join("\n");
        assert!(
            d.contains("budget") && d.contains("non imprimable") && d.contains("cote z"),
            "{d}"
        );
        let ok = json!({"triangles": 50, "dimensions": [1, 1, 1.05], "objets": [{"nom": "a", "triangles": 50, "aretes_non_manifold": 0, "faces_degenerees": 0}]});
        assert!(controle_rapport(&s, &ok).is_empty());
    }

    #[test]
    fn etendues() {
        assert_eq!(etendue(&json!({"forme": "tore", "rayons": [1, 0.25]})), 2.5);
        assert_eq!(
            etendue(&json!({"forme": "revolution", "points": [[0.5, 0], [0.2, 3]]})),
            3.0
        );
        assert_eq!(aire(&[vec![0.0, 0.0], vec![1.0, 0.0], vec![0.0, 1.0]]), 0.5);
    }

    #[test]
    fn dossier_prive_neuf_et_reserve() {
        let a = dossier_prive().unwrap();
        let b = dossier_prive().unwrap();
        assert_ne!(a, b);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&a).unwrap().permissions().mode() & 0o777,
                0o700
            );
        }
        let f = a.join("x");
        ecrit_neuf(&f, "1").unwrap();
        assert!(ecrit_neuf(&f, "2").is_err());
        fs::remove_dir_all(&a).unwrap();
        fs::remove_dir_all(&b).unwrap();
    }
}
