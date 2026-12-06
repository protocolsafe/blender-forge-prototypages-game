---
name: blender-forge
description: Créer un modèle 3D dans Blender à partir d'une description ou d'une image de référence (accessoire, mobilier, objet, décor, pièce technique, asset de jeu). La scène est décrite dans un JSON de formes, modificateurs et matériaux PBR ; l'outil Rust forge la vérifie, construit le modèle avec Blender sans fenêtre, l'exporte (.blend, .glb, .stl, .obj, .fbx), le rend sous plusieurs angles et contrôle triangles, cotes et maillage.
---

# Forge 3D

## Quand
Dès qu'il faut un modèle 3D réel, et pas une image : un asset de jeu, un objet pour une maquette, une pièce à imprimer, un décor. L'entrée est une description, une image de référence, ou les deux.

`forge` : `cargo run -q --release --manifest-path "${CLAUDE_SKILL_DIR}/Cargo.toml" --` (outil Rust, compilé au premier appel). Il faut Blender 4.2 ou plus, dans le PATH ou dans `FORGE_BLENDER`. Travaille dans un dossier temporaire, puis livre dans le dossier indiqué par l'utilisateur, par défaut `modeles/<sujet>/`.

## Méthode
1. **Brief.** Note l'usage (jeu temps réel, rendu, impression 3D), le style (réaliste, stylisé, low-poly), les cotes réelles en mètres et le budget de triangles :

   | Usage | Budget de triangles |
   |---|---|
   | petit accessoire de jeu | 500 à 5 000 |
   | objet principal de jeu | 10 000 à 30 000 |
   | rendu fixe | 50 000 et plus |
   | mobile | divise par trois |

2. **Lecture de la référence**, quand il y a une image. Regarde-la vraiment.
   - Relève la silhouette, puis les proportions en rapports (hauteur ÷ largeur, la place de chaque partie), les matières et les couleurs.
   - Repère l'angle de vue. Ce qui est caché se déduit : symétrie, usage de l'objet.
   - Décompose l'objet en volumes simples : chaque volume deviendra un objet de la scène.
3. **Scène.** Écris `scene.json` (format ci-dessous), puis lance `forge verifie scene.json`. Corrige jusqu'à « scène conforme ».
4. **Premier jet rapide.** Lance `forge construit scene.json --sortie <d> --moteur apercu --taille 512`, avec `--reference image.png` si tu as une image. Ouvre la planche (`<d>/<nom>-planche.png`) avec Read : la référence est la première case, puis viennent les vues trois-quarts, face, profil et dessus.
5. **Boucle de fidélité.** Compare la planche à la référence ou au brief, dans cet ordre : silhouette, proportions, détails, puis matières. Corrige la scène et reconstruis. Compte souvent 3 à 6 tours ; ne t'arrête pas au premier rendu « à peu près ».
6. **Rendu final.** Lance `--moteur eevee` (le défaut, rapide) ou `--moteur cycles --echantillons 128` (plus juste pour le verre et le métal, avec une vraie ombre portée si `"sol": true`). Ajoute `--formats glb,fbx` pour un moteur de jeu, ou `--formats stl` avec `"imprimable": true` pour l'impression 3D.
7. **Livraison.** Donne le `.blend` (modificateurs encore modifiables), les exports, la planche et le rapport. Termine par trois lignes : ce qui est fidèle, ce qui est approché, et la limite restante.

Codes de sortie : 0 conforme, 1 défaut (budget dépassé, cote hors tolérance, objet vide, faces dégénérées, maillage non imprimable), 2 scène refusée ou échec de Blender, avec la fin de son journal.

## Format de la scène
L'unité est le mètre et Z est la hauteur. Le sol est à z = 0 : pose l'objet dessus, pour que l'origine reste à la base, comme l'attend un moteur de jeu. Les angles sont en degrés.

```json
{
  "nom": "Lanterne", "budget_triangles": 20000,
  "cotes": {"z": 0.36, "tolerance": 0.1},
  "imprimable": false,
  "materiaux": {"fer": {"couleur": "#2b2d31", "rugosite": 0.45, "metal": 1}},
  "objets": [{"nom": "socle", "forme": "cylindre", "taille": [0.2, 0.2, 0.025], "position": [0, 0, 0.0125],
              "materiau": "fer", "modifs": [{"type": "biseau", "largeur": 0.004}]}],
  "lumieres": [],
  "rendu": {"fond": "#e9e9ec", "sol": true}
}
```

**Formes** (`forme`) :

| Forme | Paramètres |
|---|---|
| `cube`, `sphere`, `cylindre` | `taille` [x, y, z], dimensions extérieures |
| `cone` | `taille` [x, y, z] ; `sommet` = rapport du rayon du haut, de 0 à 1 |
| `icosphere` | `taille` [x, y, z] ; `niveaux` de 1 à 6 |
| `plan` | `taille` [x, y, z] (seuls x et y comptent) |
| `tore` | `rayons` [majeur, mineur] ; `segments_section` |
| `profil` | `points` [[x, y]…], un contour fermé ; `profondeur` = l'extrusion en z. Pour les pièces plates découpées : planches, plaques, lames, logos |
| `revolution` | `points` [[rayon, z]…], tournés autour de Z. Pour les vases, bouteilles, pieds tournés, roues, colonnes |
| `tube` | `chemin` [[x, y, z]…] ; `rayon` ; `ferme` ; `anguleux`. Pour les câbles, anses, tuyaux, branches, cadres |
| `metaboules` | `boules` [{position, rayon, taille?}] ; `resolution`. Pour les formes organiques douces : flammes, nuages, créatures stylisées, gouttes |
| `maillage` | `sommets` et `faces`, quand aucune forme ne convient |

**Commun à tous les objets** :
- `position`, `rotation`, `materiau`, `segments` (de 3 à 256) ;
- `lisse` : `true` lisse à 30°, `false` donne des faces plates, et un nombre est l'angle de lissage ;
- `decale` : déplace la géométrie par rapport à l'origine de l'objet, ce qui sert de pivot ;
- `parent` : la position devient relative à ce parent ;
- `outil: true` : objet invisible et non exporté, qui sert de forme de coupe aux booléens.

**Modificateurs** (`modifs`, appliqués dans l'ordre) :

| Type | Effet |
|---|---|
| `biseau` | `largeur`, `segments`. Un objet réel n'a pas d'arête parfaitement vive : un petit biseau sur chaque pièce dure fait passer de « primitive » à « objet » |
| `subdivision` | `niveaux` de 1 à 4 cumulés |
| `miroir` | `axes` : `"x"`, `"xy"`… |
| `reseau` | `nombre` et `pas` [x, y, z] en mètres : marches, étagères, lattes |
| `reseau_circulaire` | `nombre` copies autour de l'`axe`, avec `decale` pour l'écart au centre : pieds, rayons, pétales |
| `booleen` | `operation` (`difference`, `union` ou `intersection`) avec `objet`, un outil : trous, encoches, fenêtres |
| `epaisseur` | `valeur`, `decalage` : donne une paroi à une forme creuse |
| `deformation` | `genre` : `torsion` ou `courbure` avec `angle`, `effilement` ou `etirement` avec `facteur` ; `axe` |
| `deplacement` | `force`, `echelle`, `texture` (`nuages` ou `voronoi`) : roches, terrain, écorce ; à mettre après une subdivision |
| `decimation` | `ratio` : pour tenir le budget de triangles |
| `remaillage` | `taille` du voxel : soude tout en un seul maillage fermé, utile pour l'impression |
| `soudure` | `distance` |

**Matériaux PBR** :
- `couleur` ;
- `rugosite` : métal poli 0,1 à 0,3, plastique 0,4, bois 0,6, pierre ou tissu 0,8 à 0,95 ;
- `metal` : 0 ou 1, rarement entre les deux ;
- `transmission` à 1 avec un `alpha` bas pour le verre ;
- `emission` et `force_emission` pour une lampe ou une flamme.

**Lumières** : sans `lumieres`, un éclairage studio à trois points est calé sur la taille du modèle. Sinon, chaque lumière se décrit ainsi : `{type: soleil|point|zone|spot, puissance (W), position, cible ou rotation, couleur, taille}`.

## Exigence de niveau pro
- **Proportions avant détails.** Une silhouette juste avec peu de détails vaut mieux qu'un objet détaillé mal proportionné. Vérifie les cotes avec `cotes`, et compare la vue de face et la vue de profil à la référence.
- **Biseaux, épaisseurs, jeux.** Un objet réel a des arêtes adoucies, des parois épaisses et des pièces séparées par un léger jeu. Un modèle sans biseau trahit tout de suite le travail généré.
- **Matières crédibles.** Utilise trois à cinq matériaux, pas plus. Fais contraster les rugosités, et choisis les valeurs de métal franchement.
- **Budget tenu, polygones où ils se voient.** Mets des segments sur les courbes visibles et peu sur les faces plates. Ajoute `decimation` si le rapport dépasse le budget.
- **Asset propre.** Garde une origine à la base, l'échelle réelle et un nom par objet. Ne laisse aucune face dégénérée. Avec `"imprimable": true`, aucune arête ouverte n'est tolérée.

## Limites, à dire franchement
- Ce qui se décompose en volumes est bien reproduit : objets manufacturés, mobilier, architecture, accessoires, armes de jeu stylisées, véhicules simples.
- Un visage ou un animal réaliste, ou un tissu drapé, reste une approximation, et il faut le dire avant de commencer.
- Pour un personnage réaliste fidèle à une photo, la vraie réponse est un outil image→3D spécialisé (souvent payant) ou un sculpteur : propose-le sans l'engager. Une dépense n'a lieu qu'après le « oui » de l'utilisateur, et aucune clé ne s'écrit dans un fichier.

## Garde-fous
- Ne reproduis aucun personnage, logo, produit de marque ni design protégé d'un tiers : une référence sert d'inspiration de style, pas de modèle à copier.
- Aucune personne réelle reconnaissable.
- L'agent ne publie ni ne vend rien : il livre les fichiers, et l'utilisateur décide de leur usage.
