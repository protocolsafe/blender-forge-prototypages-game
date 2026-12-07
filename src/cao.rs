//! Mode CAO : une pièce décrite par du code (JSON, en millimètres) devient un solide B-rep exact, construit par le
//! noyau Rust truck (primitives, extrusions d'esquisses, révolutions, booléens, répétitions). La forge en sort un
//! .step (échange avec les logiciels de CAO et la fabrication), un .stl (impression 3D), un rapport de cotes,
//! volume et masse, puis la planche de rendu par le pipeline habituel (forme « importe »).

use super::{absolu, base_fichier, cmd_construit, lit_json, usage, Args, Usage, R};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::f64::consts::PI;

use std::fs;
use std::io::Write;
use std::path::Path;
use truck_meshalgo::prelude::*;
use truck_modeling::*;
use truck_stepio::out::{CompleteStepDisplay, StepHeaderDescriptor, StepModel};

const FORMES: [&str; 7] = ["boite", "cylindre", "cone", "sphere", "tore", "extrusion", "revolution"];
const OPERATIONS: [&str; 3] = ["union", "difference", "intersection"];
/// Tolérances essayées dans l'ordre pour un booléen : le noyau échoue parfois entre deux surfaces courbes à
/// tolérance fine et réussit plus large. La tolérance retenue est écrite dans le rapport.
const TOLERANCES_BOOLEENS: [f64; 4] = [0.05, 0.1, 0.2, 0.4];
const TOLERANCE_COTES_MM: f64 = 0.01;
/// Options de rendu relayées à `construit`.
const RELAIS: [&str; 5] = ["vues", "moteur", "taille", "echantillons", "formats"];

// ---------------------------------------------------------------- vérification du JSON

struct Constats {
    erreurs: Vec<String>,
}

impl Constats {
    fn err(&mut self, m: String) {
        self.erreurs.push(m);
    }
}

fn nombre(v: Option<&Value>) -> Option<f64> {
    v.and_then(Value::as_f64).filter(|x| x.is_finite())
}

fn vecteur(v: Option<&Value>, n: usize) -> Option<Vec<f64>> {
    let a = v?.as_array()?;
    let r: Vec<f64> = a.iter().filter_map(|x| nombre(Some(x))).collect();
    (a.len() == n && r.len() == n).then_some(r)
}

fn positif(c: &mut Constats, ou: &str, k: &str, o: &Value) -> Option<f64> {
    match nombre(o.get(k)) {
        Some(x) if x > 0.0 && x <= 100_000.0 => Some(x),
        _ => {
            c.err(format!("{ou} : « {k} » nombre en mm, plus grand que 0 et au plus 100 000"));
            None
        }
    }
}

/// Rayon donné par « rayon » ou par « diametre ».
fn rayon(c: &mut Constats, ou: &str, o: &Value, k: &str, kd: &str) -> Option<f64> {
    match (o.get(k), o.get(kd)) {
        (Some(_), None) => positif(c, ou, k, o),
        (None, Some(_)) => positif(c, ou, kd, o).map(|d| d / 2.0),
        _ => {
            c.err(format!("{ou} : donner « {k} » ou « {kd} » (un seul des deux)"));
            None
        }
    }
}

/// Points d'esquisse : [x, y] ou un arc {"par": [x, y], "vers": [x, y]} depuis le point précédent.
fn esquisse(c: &mut Constats, ou: &str, o: &Value, min: usize) {
    let Some(ps) = o["points"].as_array() else {
        c.err(format!("{ou} : « points » liste de points [x, y] (ou d'arcs {{\"par\": [x, y], \"vers\": [x, y]}})"));
        return;
    };
    if ps.len() < min || ps.len() > 2000 {
        c.err(format!("{ou} : « points » de {min} à 2000 éléments"));
    }
    for (i, p) in ps.iter().enumerate() {
        let ok = if p.is_array() {
            vecteur(Some(p), 2).is_some()
        } else {
            i > 0 && vecteur(p.get("par"), 2).is_some() && vecteur(p.get("vers"), 2).is_some()
        };
        if !ok {
            c.err(format!("{ou}.points[{i}] : [x, y], ou un arc {{\"par\": [x, y], \"vers\": [x, y]}} (pas en premier)"));
        }
    }
}

fn verifie_noeud(c: &mut Constats, ou: &str, o: &Value, prof: usize) {
    if prof > 64 {
        c.err(format!("{ou} : arbre trop profond (64 niveaux au plus)"));
        return;
    }
    let Some(obj) = o.as_object() else {
        c.err(format!("{ou} : un objet JSON est attendu"));
        return;
    };
    let ops: Vec<&str> = OPERATIONS.iter().copied().filter(|k| obj.contains_key(*k)).collect();
    match (obj.get("forme").and_then(Value::as_str), ops.as_slice()) {
        (Some(f), []) => verifie_forme(c, ou, f, o),
        (None, [op]) => match o[*op].as_array() {
            Some(l) if !l.is_empty() && l.len() <= 500 => {
                if *op != "union" && l.len() < 2 {
                    c.err(format!("{ou} : « {op} » demande au moins deux éléments"));
                }
                for (i, x) in l.iter().enumerate() {
                    verifie_noeud(c, &format!("{ou}.{op}[{i}]"), x, prof + 1);
                }
            }
            _ => c.err(format!("{ou} : « {op} » liste de 1 à 500 éléments")),
        },
        _ => {
            c.err(format!(
                "{ou} : une « forme » ({}) ou une opération ({}), une seule",
                FORMES.join(", "),
                OPERATIONS.join(", ")
            ));
            return;
        }
    }
    for k in obj.keys() {
        let connu = ["forme", "position", "rotation", "repete", "nom", "taille", "rayon", "diametre", "hauteur",
            "rayon_haut", "diametre_haut", "rayons", "points", "angle"]
            .contains(&k.as_str())
            || OPERATIONS.contains(&k.as_str());
        if !connu {
            c.err(format!("{ou} : clé inconnue « {k} »"));
        }
    }
    for k in ["position", "rotation"] {
        if o.get(k).is_some() && vecteur(o.get(k), 3).is_none() {
            c.err(format!("{ou} : « {k} » [x, y, z] ({})", if k == "position" { "mm" } else { "degrés" }));
        }
    }
    if let Some(r) = o.get("repete") {
        let n = r["nombre"].as_u64().is_some_and(|n| (2..=1000).contains(&n));
        let forme = match (r.get("pas"), r.get("angle")) {
            (Some(p), None) => vecteur(Some(p), 3).is_some(),
            (None, Some(a)) => nombre(Some(a)).is_some_and(|a| a > 0.0 && a <= 360.0),
            (None, None) => true,
            _ => false,
        };
        if !(n && forme) {
            c.err(format!(
                "{ou} : « repete » {{\"nombre\": 2 à 1000, \"pas\": [dx, dy, dz]}} (en ligne) ou {{\"nombre\": n, \"angle\": degrés}} (autour de Z, 360 par défaut)"
            ));
        }
    }
}

fn verifie_forme(c: &mut Constats, ou: &str, f: &str, o: &Value) {
    match f {
        "boite" => match vecteur(o.get("taille"), 3) {
            Some(t) if t.iter().all(|x| *x > 0.0 && *x <= 100_000.0) => {}
            _ => c.err(format!("{ou} : « taille » [x, y, z] en mm, chaque valeur > 0")),
        },
        "cylindre" => {
            rayon(c, ou, o, "rayon", "diametre");
            positif(c, ou, "hauteur", o);
        }
        "cone" => {
            rayon(c, ou, o, "rayon", "diametre");
            positif(c, ou, "hauteur", o);
            if o.get("rayon_haut").or(o.get("diametre_haut")).is_some() {
                let h = match (nombre(o.get("rayon_haut")), nombre(o.get("diametre_haut"))) {
                    (Some(r), None) => Some(r),
                    (None, Some(d)) => Some(d / 2.0),
                    _ => None,
                };
                if !h.is_some_and(|h| h >= 0.0) {
                    c.err(format!("{ou} : « rayon_haut » (ou « diametre_haut ») ≥ 0, un seul des deux"));
                }
            }
        }
        "sphere" => {
            rayon(c, ou, o, "rayon", "diametre");
        }
        "tore" => match vecteur(o.get("rayons"), 2) {
            Some(r) if r[1] > 0.0 && r[0] > r[1] => {}
            _ => c.err(format!("{ou} : « rayons » [R, r] en mm, R > r > 0")),
        },
        "extrusion" => {
            esquisse(c, ou, o, 3);
            positif(c, ou, "hauteur", o);
        }
        "revolution" => {
            esquisse(c, ou, o, 3);
            if let Some(ps) = o["points"].as_array() {
                if ps.iter().any(|p| {
                    let q = if p.is_array() { vecteur(Some(p), 2) } else { vecteur(p.get("vers"), 2) };
                    q.is_some_and(|q| q[0] < 0.0)
                }) {
                    c.err(format!("{ou} : profil de révolution en [r, z] avec r ≥ 0 (axe Z)"));
                }
            }
            if o.get("angle").is_some() && !nombre(o.get("angle")).is_some_and(|a| a > 0.0 && a <= 360.0) {
                c.err(format!("{ou} : « angle » en degrés, de 0 (exclu) à 360"));
            }
        }
        _ => c.err(format!("{ou} : forme inconnue « {f} » ({})", FORMES.join(", "))),
    }
}

fn verifie_piece(p: &Value) -> Vec<String> {
    let mut c = Constats { erreurs: Vec::new() };
    if !p.is_object() {
        return vec!["la pièce doit être un objet JSON".into()];
    }
    if !p["nom"].as_str().is_some_and(|n| !n.trim().is_empty()) {
        c.err("« nom » obligatoire".into());
    }
    match p.get("corps") {
        Some(x) => verifie_noeud(&mut c, "corps", x, 0),
        None => c.err("« corps » obligatoire : une forme ou une opération".into()),
    }
    if p.get("tolerance").is_some() && !nombre(p.get("tolerance")).is_some_and(|t| (0.001..=2.0).contains(&t)) {
        c.err("« tolerance » du maillage en mm, de 0,001 à 2".into());
    }
    if p.get("densite").is_some() && !nombre(p.get("densite")).is_some_and(|d| d > 0.0 && d < 30.0) {
        c.err("« densite » en g/cm³ (acier 7,85 ; aluminium 2,70 ; PLA 1,24)".into());
    }
    if p.get("cotes").is_some() && !vecteur(p.get("cotes"), 3).is_some_and(|v| v.iter().all(|x| *x > 0.0)) {
        c.err("« cotes » [x, y, z] attendues en mm (encombrement), chaque valeur > 0".into());
    }
    if p.get("materiau").is_some() && !p["materiau"].is_object() {
        c.err("« materiau » : un matériau de la forge (couleur, rugosite, metal…)".into());
    }
    c.erreurs
}

// ---------------------------------------------------------------- construction B-rep

fn p3(x: f64, y: f64, z: f64) -> Point3 {
    Point3::new(x, y, z)
}

/// Volume signé d'un maillage grossier : sert à orienter chaque primitive vers l'extérieur.
fn volume_grossier(s: &Solid) -> f64 {
    let m = s.triangulation(0.5).to_polygon();
    let p = m.positions();
    m.faces()
        .triangle_iter()
        .map(|t| p[t[0].pos].to_vec().dot(p[t[1].pos].to_vec().cross(p[t[2].pos].to_vec())) / 6.0)
        .sum()
}

/// Le sens des faces d'un balayage dépend du sens de l'esquisse : on retourne le solide s'il est à l'envers.
fn oriente(mut s: Solid) -> Solid {
    if volume_grossier(&s) < 0.0 {
        s.not();
    }
    s
}

fn disque(cx: f64, cy: f64, r: f64, z: f64) -> R<Face> {
    let v = builder::vertex(p3(cx + r, cy, z));
    let w = builder::rsweep(&v, p3(cx, cy, z), Vector3::unit_z(), Rad(7.0));
    builder::try_attach_plane(&[w]).map_err(|e| Usage(format!("disque : {e}")))
}

/// Fil fermé d'une esquisse : segments et arcs dans le plan donné par `plan` (2D → 3D).
fn fil(pts: &[Value], plan: impl Fn(f64, f64) -> Point3) -> R<Wire> {
    let pt = |v: &Value| {
        let a = v.as_array().map(|a| (a[0].as_f64().unwrap_or(0.0), a[1].as_f64().unwrap_or(0.0)));
        a.unwrap_or((0.0, 0.0))
    };
    let mut sommets: Vec<Vertex> = Vec::new();
    let mut arcs: Vec<Option<Point3>> = Vec::new(); // arc qui arrive au sommet i : point de passage
    for p in pts {
        if p.is_array() {
            let (x, y) = pt(p);
            sommets.push(builder::vertex(plan(x, y)));
            arcs.push(None);
        } else {
            let (x, y) = pt(&p["vers"]);
            let (px, py) = pt(&p["par"]);
            sommets.push(builder::vertex(plan(x, y)));
            arcs.push(Some(plan(px, py)));
        }
    }
    // un arc final qui revient au premier point referme l'esquisse : il devient l'arc de fermeture
    let mut fermeture = None;
    if sommets.len() >= 3 && sommets[0].point().distance(sommets[sommets.len() - 1].point()) < 1e-9 {
        sommets.pop();
        fermeture = arcs.pop().flatten();
        if fermeture.is_none() {
            return usage("esquisse : le dernier point répète le premier (inutile : l'esquisse se referme seule)");
        }
    }
    let n = sommets.len();
    let mut w = Wire::new();
    for i in 0..n {
        let (a, b) = (&sommets[i], &sommets[(i + 1) % n]);
        if a.point().distance(b.point()) < 1e-9 {
            return usage("esquisse : deux points consécutifs confondus (le dernier ne doit pas répéter le premier)");
        }
        let arc = if i + 1 < n { arcs[i + 1] } else { fermeture };
        w.push_back(match arc {
            Some(m) => builder::circle_arc(a, b, m),
            None => builder::line(a, b),
        });
    }
    Ok(w)
}

fn primitive(o: &Value) -> R<Solid> {
    let f = o["forme"].as_str().unwrap_or("");
    let r_de = |k: &str, kd: &str| nombre(o.get(k)).or(nombre(o.get(kd)).map(|d| d / 2.0)).unwrap_or(0.0);
    let h = nombre(o.get("hauteur")).unwrap_or(0.0);
    let s = match f {
        "boite" => {
            let t = vecteur(o.get("taille"), 3).unwrap_or(vec![1.0; 3]);
            let v = builder::vertex(p3(-t[0] / 2.0, -t[1] / 2.0, 0.0));
            let e = builder::tsweep(&v, Vector3::new(t[0], 0.0, 0.0));
            let fa = builder::tsweep(&e, Vector3::new(0.0, t[1], 0.0));
            builder::tsweep(&fa, Vector3::new(0.0, 0.0, t[2]))
        }
        // cylindre extrudé (disque balayé) : bien plus sûr dans les booléens qu'une révolution sur l'axe
        "cylindre" => builder::tsweep(&disque(0.0, 0.0, r_de("rayon", "diametre"), 0.0)?, Vector3::new(0.0, 0.0, h)),
        "cone" => {
            let (r1, r2) = (r_de("rayon", "diametre"), r_de("rayon_haut", "diametre_haut"));
            let mut pts = vec![json!([0.0, 0.0]), json!([r1, 0.0])];
            pts.push(json!([r2, h]));
            if r2 > 0.0 {
                pts.push(json!([0.0, h]));
            }
            revolution(&pts, 360.0)?
        }
        "sphere" => {
            let r = r_de("rayon", "diametre");
            revolution(&[json!([0.0, -r]), json!({"par": [r, 0.0], "vers": [0.0, r]})], 360.0)?
        }
        "tore" => {
            let rr = vecteur(o.get("rayons"), 2).unwrap_or(vec![2.0, 1.0]);
            let v = builder::vertex(p3(rr[0] + rr[1], 0.0, 0.0));
            let w = builder::rsweep(&v, p3(rr[0], 0.0, 0.0), Vector3::unit_y(), Rad(7.0));
            let fa = builder::try_attach_plane(&[w]).map_err(|e| Usage(format!("tore : {e}")))?;
            builder::rsweep(&fa, Point3::origin(), Vector3::unit_z(), Rad(7.0))
        }
        "extrusion" => {
            let w = fil(o["points"].as_array().map_or(&[][..], Vec::as_slice), |x, y| p3(x, y, 0.0))?;
            let fa = builder::try_attach_plane(&[w])
                .map_err(|e| Usage(format!("esquisse non plane ou qui se recoupe : {e}")))?;
            builder::tsweep(&fa, Vector3::new(0.0, 0.0, h))
        }
        "revolution" => revolution(
            o["points"].as_array().map_or(&[][..], Vec::as_slice),
            nombre(o.get("angle")).unwrap_or(360.0),
        )?,
        _ => return usage(format!("forme inconnue « {f} »")),
    };
    Ok(oriente(s))
}

/// Profil [r, z] dans le plan XZ, tourné autour de Z.
fn revolution(pts: &[Value], angle: f64) -> R<Solid> {
    let mut w = fil(pts, |r, z| p3(r, 0.0, z))?;
    // profil qui longe l'axe sur un tour complet : on retire ce segment et truck referme le solide sans arête
    // dégénérée au pôle (un balayage de face en laisse, et les booléens échouent alors sur cette pièce)
    let sur_axe = |v: &Vertex| v.point().x.abs() < 1e-9;
    if let Some(k) = w.iter().position(|e| sur_axe(e.front()) && sur_axe(e.back())) {
        if angle >= 360.0 {
            for _ in 0..=k {
                let e = w.pop_front().ok_or_else(|| Usage("profil de révolution vide".into()))?;
                w.push_back(e);
            }
            w.pop_back();
            return Ok(Solid::new(vec![builder::cone(&w, Vector3::unit_z(), Rad(2.0 * PI))]));
        }
    }
    let fa = builder::try_attach_plane(&[w]).map_err(|e| Usage(format!("profil de révolution : {e}")))?;
    let a = if angle >= 360.0 { 7.0 } else { angle.to_radians() };
    Ok(builder::rsweep(&fa, Point3::origin(), Vector3::unit_z(), Rad(a)))
}

/// Rotation X puis Y puis Z autour de l'origine (degrés), puis translation.
fn place(s: Solid, o: &Value) -> Solid {
    let mut s = s;
    if let Some(r) = vecteur(o.get("rotation"), 3) {
        for (a, axe) in r.iter().zip([Vector3::unit_x(), Vector3::unit_y(), Vector3::unit_z()]) {
            if *a != 0.0 {
                s = builder::rotated(&s, Point3::origin(), axe, Rad(a.to_radians()));
            }
        }
    }
    if let Some(p) = vecteur(o.get("position"), 3) {
        s = builder::translated(&s, Vector3::new(p[0], p[1], p[2]));
    }
    s
}

fn copies(s: Solid, o: &Value) -> Vec<Solid> {
    let Some(r) = o.get("repete") else { return vec![s] };
    let n = r["nombre"].as_u64().unwrap_or(1) as usize;
    if let Some(p) = vecteur(r.get("pas"), 3) {
        return (0..n)
            .map(|k| builder::translated(&s, Vector3::new(p[0], p[1], p[2]) * k as f64))
            .collect();
    }
    let total = nombre(r.get("angle")).unwrap_or(360.0);
    let pas = if total >= 360.0 { 360.0 / n as f64 } else { total / (n - 1) as f64 };
    (0..n)
        .map(|k| builder::rotated(&s, Point3::origin(), Vector3::unit_z(), Rad((pas * k as f64).to_radians())))
        .collect()
}

struct Atelier {
    /// plus grande tolérance qu'un booléen a dû prendre
    tolerance_max: f64,
    operations: usize,
}

impl Atelier {
    fn booleen(&mut self, ou: &str, op: &str, a: &Solid, b: &Solid) -> R<Solid> {
        for tol in TOLERANCES_BOOLEENS {
            let r = match op {
                "union" => truck_shapeops::or(a, b, tol),
                "difference" => {
                    let mut nb = b.clone();
                    nb.not();
                    truck_shapeops::and(a, &nb, tol)
                }
                _ => truck_shapeops::and(a, b, tol),
            };
            if let Some(s) = r {
                self.tolerance_max = self.tolerance_max.max(tol);
                self.operations += 1;
                return Ok(s);
            }
        }
        usage(format!(
            "{ou} : le noyau n'a pas pu calculer « {op} ». Causes habituelles : deux faces confondues \
             (faire dépasser l'outil d'une différence d'au moins 0,1 mm au-delà de la pièce ; en union, \
             faire entrer la pièce ajoutée d'au moins 0,1 mm dans l'autre), une tangence, ou un résultat vide."
        ))
    }

    fn construit(&mut self, ou: &str, o: &Value) -> R<Vec<Solid>> {
        let s = if o.get("forme").is_some() {
            primitive(o).map_err(|Usage(m)| Usage(format!("{ou} : {m}")))?
        } else {
            let op = OPERATIONS.iter().copied().find(|k| o.get(*k).is_some()).unwrap_or("union");
            let enfants = o[op].as_array().cloned().unwrap_or_default();
            let mut listes = Vec::new();
            for (i, x) in enfants.iter().enumerate() {
                listes.push(self.construit(&format!("{ou}.{op}[{i}]"), x)?);
            }
            let mut it = listes.into_iter();
            let premiers = it.next().unwrap_or_default();
            let mut acc = self.reunit(ou, premiers)?;
            for l in it {
                if op == "intersection" {
                    let b = self.reunit(ou, l)?;
                    acc = self.booleen(ou, op, &acc, &b)?;
                } else {
                    for b in l {
                        acc = self.booleen(ou, op, &acc, &b)?;
                    }
                }
            }
            acc
        };
        Ok(copies(place(s, o), o))
    }

    fn reunit(&mut self, ou: &str, l: Vec<Solid>) -> R<Solid> {
        let mut it = l.into_iter();
        let mut acc = it.next().ok_or_else(|| Usage(format!("{ou} : liste vide")))?;
        for b in it {
            acc = self.booleen(ou, "union", &acc, &b)?;
        }
        Ok(acc)
    }
}

// ---------------------------------------------------------------- maillage, mesures et fichiers

struct Maillage {
    points: Vec<Point3>,
    triangles: Vec<[usize; 3]>,
}

/// Maillage indexé sans le filtre de truck (ses normales valent NaN au pôle d'une révolution) : sommets fusionnés
/// sur une grille de 1e-4 mm, triangles dégénérés retirés.
fn maille(s: &Solid, tol: f64) -> Maillage {
    let m = s.triangulation(tol).to_polygon();
    let mut index: HashMap<(i64, i64, i64), usize> = HashMap::new();
    let mut points = Vec::new();
    let corresp: Vec<usize> = m
        .positions()
        .iter()
        .map(|q| {
            let k = ((q.x * 1e4).round() as i64, (q.y * 1e4).round() as i64, (q.z * 1e4).round() as i64);
            *index.entry(k).or_insert_with(|| {
                points.push(*q);
                points.len() - 1
            })
        })
        .collect();
    let triangles = m
        .faces()
        .triangle_iter()
        .map(|t| [corresp[t[0].pos], corresp[t[1].pos], corresp[t[2].pos]])
        .filter(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2])
        .collect();
    Maillage { points, triangles }
}

impl Maillage {
    fn volume(&self) -> f64 {
        let p = &self.points;
        self.triangles
            .iter()
            .map(|t| p[t[0]].to_vec().dot(p[t[1]].to_vec().cross(p[t[2]].to_vec())) / 6.0)
            .sum()
    }
    fn surface(&self) -> f64 {
        let p = &self.points;
        self.triangles.iter().map(|t| (p[t[1]] - p[t[0]]).cross(p[t[2]] - p[t[0]]).magnitude() / 2.0).sum()
    }
    fn encombrement(&self) -> ([f64; 3], [f64; 3]) {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for q in &self.points {
            for (k, x) in [q.x, q.y, q.z].into_iter().enumerate() {
                lo[k] = lo[k].min(x);
                hi[k] = hi[k].max(x);
            }
        }
        (lo, hi)
    }
    /// Arêtes qui ne bordent pas exactement deux triangles : 0 pour un solide fermé (étanche).
    fn aretes_ouvertes(&self) -> usize {
        let mut a: HashMap<(usize, usize), u32> = HashMap::new();
        for t in &self.triangles {
            for (i, j) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                *a.entry((i.min(j), i.max(j))).or_insert(0) += 1;
            }
        }
        a.values().filter(|&&n| n != 2).count()
    }
    fn stl(&self, nom: &str) -> Vec<u8> {
        let mut b = Vec::with_capacity(84 + 50 * self.triangles.len());
        let mut entete = format!("forge cao : {nom} (mm)").into_bytes();
        entete.resize(80, b' ');
        b.extend_from_slice(&entete);
        b.extend_from_slice(&(self.triangles.len() as u32).to_le_bytes());
        for t in &self.triangles {
            let [a, c, d] = [self.points[t[0]], self.points[t[1]], self.points[t[2]]];
            let n = (c - a).cross(d - a);
            let n = if n.magnitude() > 0.0 { n.normalize() } else { n };
            for v in [n.x, n.y, n.z, a.x, a.y, a.z, c.x, c.y, c.z, d.x, d.y, d.z] {
                b.extend_from_slice(&(v as f32).to_le_bytes());
            }
            b.extend_from_slice(&[0, 0]);
        }
        b
    }
}

fn step(s: &Solid, nom: &str) -> String {
    let c = s.compress();
    let entete = StepHeaderDescriptor {
        file_name: format!("{nom}.step"),
        organization_system: "forge cao (blender-forge-prototypages-game, noyau truck)".into(),
        ..Default::default()
    };
    CompleteStepDisplay::new(StepModel::from(&c), entete).to_string()
}

fn ecrit(chemin: &Path, octets: &[u8]) -> R<()> {
    fs::File::create(chemin)
        .and_then(|mut f| f.write_all(octets))
        .map_err(|e| Usage(format!("{} : {e}", chemin.display())))
}

/// Construit la pièce : solide, maillage, mesures. Sans fichier ni Blender (sert aussi aux tests).
fn fabrique(p: &Value) -> R<(Solid, Maillage, Value)> {
    let erreurs = verifie_piece(p);
    if !erreurs.is_empty() {
        for e in &erreurs {
            println!("ERREUR {e}");
        }
        return usage(format!("pièce refusée : {} erreur(s)", erreurs.len()));
    }
    let mut at = Atelier { tolerance_max: 0.0, operations: 0 };
    let l = at.construit("corps", &p["corps"])?;
    let s = at.reunit("corps", l)?;
    let tol = nombre(p.get("tolerance")).unwrap_or(0.02);
    let m = maille(&s, tol);
    let (lo, hi) = m.encombrement();
    let taille: Vec<f64> = (0..3).map(|k| hi[k] - lo[k]).collect();
    let volume = m.volume();
    let mut rap = json!({
        "nom": p["nom"],
        "unite": "mm",
        "encombrement_mm": taille,
        "min_mm": lo, "max_mm": hi,
        "volume_mm3": volume,
        "surface_mm2": m.surface(),
        "faces_brep": s.boundaries().iter().map(|sh| sh.len()).sum::<usize>(),
        "triangles": m.triangles.len(),
        "aretes_ouvertes": m.aretes_ouvertes(),
        "booleens": at.operations,
        "tolerance_booleens_mm": at.tolerance_max,
        "tolerance_maillage_mm": tol,
    });
    if let Some(d) = nombre(p.get("densite")) {
        rap["masse_g"] = json!(volume / 1000.0 * d);
    }
    let mut defauts = Vec::new();
    if volume <= 0.0 {
        defauts.push("volume nul ou négatif : solide vide ou retourné".to_string());
    }
    if m.aretes_ouvertes() > 0 {
        defauts.push(format!("{} arête(s) ouverte(s) : le maillage n'est pas étanche", m.aretes_ouvertes()));
    }
    if let Some(c) = vecteur(p.get("cotes"), 3) {
        for (k, axe) in ["x", "y", "z"].iter().enumerate() {
            // le maillage reste dans la tolérance du vrai solide : l'écart permis l'inclut
            if (taille[k] - c[k]).abs() > TOLERANCE_COTES_MM + tol {
                defauts.push(format!("cote {axe} : {:.3} mm mesurés pour {} mm attendus", taille[k], c[k]));
            }
        }
    }
    rap["defauts"] = json!(defauts);
    Ok((s, m, rap))
}

pub fn cmd_cao(a: &Args) -> R<u8> {
    let chemin = a.position(0)?;
    let p = lit_json(&chemin)?;
    let sortie = absolu(Path::new(
        a.option("sortie").ok_or_else(|| Usage("--sortie <dossier> obligatoire".into()))?,
    ))?;
    let nom = p["nom"].as_str().unwrap_or("piece").to_string();
    let base = base_fichier(&nom);
    let (s, m, rap) = fabrique(&p)?;
    fs::create_dir_all(&sortie).map_err(|e| Usage(format!("{} : {e}", sortie.display())))?;
    let (f_step, f_stl, f_rap) = (
        sortie.join(format!("{base}.step")),
        sortie.join(format!("{base}.stl")),
        sortie.join(format!("{base}-cao.json")),
    );
    ecrit(&f_step, step(&s, &base).as_bytes())?;
    ecrit(&f_stl, &m.stl(&nom))?;
    ecrit(&f_rap, serde_json::to_string_pretty(&rap).unwrap_or_default().as_bytes())?;

    let t = &rap["encombrement_mm"];
    println!(
        "{nom} : {:.2} × {:.2} × {:.2} mm, volume {:.1} cm³{}, {} faces B-rep, {} triangles",
        t[0].as_f64().unwrap_or(0.0),
        t[1].as_f64().unwrap_or(0.0),
        t[2].as_f64().unwrap_or(0.0),
        rap["volume_mm3"].as_f64().unwrap_or(0.0) / 1000.0,
        rap["masse_g"].as_f64().map_or(String::new(), |g| format!(", masse {g:.1} g")),
        rap["faces_brep"],
        rap["triangles"],
    );
    if rap["tolerance_booleens_mm"].as_f64().unwrap_or(0.0) > TOLERANCES_BOOLEENS[0] {
        println!(
            "note : un booléen n'a abouti qu'à {} mm de tolérance (intersection approchée à cette précision dans le .step)",
            rap["tolerance_booleens_mm"]
        );
    }
    println!("écrits : {}, {}, {}", f_step.display(), f_stl.display(), f_rap.display());
    let defauts: Vec<String> = rap["defauts"]
        .as_array()
        .map(|l| l.iter().filter_map(|x| x.as_str().map(String::from)).collect())
        .unwrap_or_default();
    for d in &defauts {
        println!("DÉFAUT {d}");
    }
    if a.drapeau("sans-rendu") {
        return Ok(if defauts.is_empty() { 0 } else { 1 });
    }

    // planche : la pièce passe en mètres dans le pipeline habituel (forme « importe »), à sa hauteur réelle
    let hauteur = t[2].as_f64().unwrap_or(1.0) / 1000.0;
    let materiau = p.get("materiau").cloned().unwrap_or(json!({"couleur": "#b4b9bf", "rugosite": 0.45, "metal": 0}));
    let scene = json!({
        "nom": nom,
        "budget_triangles": (m.triangles.len() * 6 / 5).max(50_000),
        "materiaux": {"matiere": materiau},
        "objets": [{"nom": base, "forme": "importe", "fichier": f_stl.file_name().map(|f| f.to_string_lossy().into_owned()),
                    "hauteur": hauteur, "materiau": "matiere", "lisse": 30}],
    });
    let f_scene = sortie.join(format!("{base}-scene.json"));
    ecrit(&f_scene, serde_json::to_string_pretty(&scene).unwrap_or_default().as_bytes())?;
    let mut options: HashMap<String, String> = RELAIS
        .iter()
        .filter_map(|k| a.option(k).map(|v| (k.to_string(), v.to_string())))
        .collect();
    options.insert("sortie".into(), sortie.display().to_string());
    let code = cmd_construit(&Args {
        positions: vec![f_scene.display().to_string()],
        options,
        drapeaux: HashSet::new(),
    })?;
    Ok(if defauts.is_empty() { code } else { code.max(1) })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(p: &Value) -> (Solid, Maillage, Value) {
        fabrique(p).unwrap_or_else(|Usage(e)| panic!("{e}"))
    }

    fn piece(corps: Value) -> Value {
        json!({"nom": "essai", "corps": corps})
    }

    #[test]
    fn plaque_percee_aux_cotes() {
        let p = json!({"nom": "plaque", "densite": 2.7, "cotes": [80, 50, 25], "corps": {"union": [
            {"difference": [
                {"forme": "boite", "taille": [80, 50, 10]},
                {"forme": "cylindre", "diametre": 8, "hauteur": 12, "position": [30, 15, -1],
                 "repete": {"nombre": 2, "pas": [-60, 0, 0]}},
                {"forme": "cylindre", "diametre": 8, "hauteur": 12, "position": [30, -15, -1],
                 "repete": {"nombre": 2, "pas": [-60, 0, 0]}}
            ]},
            {"forme": "cylindre", "rayon": 12, "hauteur": 16, "position": [0, 0, 9]}
        ]}});
        let (_, m, rap) = ok(&p);
        assert_eq!(m.aretes_ouvertes(), 0, "maillage étanche");
        assert!(rap["defauts"].as_array().unwrap().is_empty(), "{rap}");
        // 80·50·10 − 4·π·4²·10 + π·12²·15
        let attendu = 40_000.0 - 4.0 * PI * 160.0 + PI * 144.0 * 15.0;
        let v = rap["volume_mm3"].as_f64().unwrap();
        assert!((v - attendu).abs() / attendu < 0.01, "volume {v} pour {attendu}");
        assert!(rap["masse_g"].as_f64().unwrap() > 100.0);
    }

    #[test]
    fn revolution_et_cone_orientes() {
        let (_, m, rap) = ok(&piece(json!({"forme": "revolution",
            "points": [[0, 0], [10, 0], [10, 20], [6, 20], [6, 50], [0, 50]]})));
        let attendu = PI * (100.0 * 20.0 + 36.0 * 30.0);
        assert!((m.volume() - attendu).abs() / attendu < 0.01, "{rap}");
        let (_, m, _) = ok(&piece(json!({"forme": "cone", "rayon": 10, "hauteur": 30})));
        assert!(m.volume() > 0.0 && m.aretes_ouvertes() == 0);
    }

    #[test]
    fn esquisse_avec_arc() {
        // demi-disque de rayon 10 extrudé de 5 : π·100/2·5
        let (_, m, _) = ok(&piece(json!({"forme": "extrusion", "hauteur": 5,
            "points": [[-10, 0], [10, 0], {"par": [0, 10], "vers": [-10, 0]}]})));
        let attendu = PI * 50.0 * 5.0;
        assert!((m.volume() - attendu).abs() / attendu < 0.01, "volume {}", m.volume());
    }

    #[test]
    fn cotes_fausses_signalees() {
        let p = json!({"nom": "b", "cotes": [10, 10, 11], "corps": {"forme": "boite", "taille": [10, 10, 10]}});
        let (_, _, rap) = ok(&p);
        assert_eq!(rap["defauts"].as_array().unwrap().len(), 1, "{rap}");
    }

    #[test]
    fn pieces_invalides_refusees() {
        for (corps, mot) in [
            (json!({"forme": "boite"}), "taille"),
            (json!({"forme": "cylindre", "rayon": 2, "diametre": 4, "hauteur": 1}), "un seul"),
            (json!({"forme": "boite", "taille": [1, 1, 1], "union": []}), "une seule"),
            (json!({"difference": [{"forme": "sphere", "rayon": 1}]}), "au moins deux"),
            (json!({"forme": "tore", "rayons": [1, 2]}), "R > r"),
            (json!({"forme": "boite", "taille": [1, 1, 1], "couleur": "rouge"}), "clé inconnue"),
            (json!({"forme": "boite", "taille": [1, 1, 1], "repete": {"nombre": 1}}), "repete"),
            (json!({"forme": "revolution", "points": [[-1, 0], [1, 0], [1, 1]]}), "r ≥ 0"),
        ] {
            let e = verifie_piece(&piece(corps.clone())).join(" | ");
            assert!(e.contains(mot), "{corps} : « {mot} » attendu dans « {e} »");
        }
        assert!(verifie_piece(&piece(json!({"forme": "sphere", "rayon": 3}))).is_empty());
    }

    #[test]
    fn step_et_stl_ecrits() {
        let (s, m, _) = ok(&piece(json!({"forme": "cylindre", "rayon": 5, "hauteur": 10})));
        let st = step(&s, "essai");
        assert!(st.starts_with("ISO-10303-21;") && st.contains("MANIFOLD_SOLID_BREP"));
        let b = m.stl("essai");
        let n = u32::from_le_bytes([b[80], b[81], b[82], b[83]]) as usize;
        assert_eq!(b.len(), 84 + 50 * n);
    }
}
