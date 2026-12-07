---
name: blender-forge-prototypages-game
description: Prototyper un asset de jeu 3D dans Blender à partir d'une description ou d'une image de référence (personnage, créature, accessoire, mobilier, décor, pièce technique). La scène est décrite dans un JSON de formes, modificateurs et matériaux PBR ; l'outil Rust forge la vérifie, construit le modèle avec Blender sans fenêtre, lui pose au besoin un squelette avec une pose et deux animations de test, l'exporte (.blend, .glb, .stl, .obj, .fbx), le rend sous plusieurs angles et contrôle triangles, cotes et maillage. Mode CAO pour les pièces mécaniques décrites par du code, aux cotes exactes en mm, exportées en STEP et STL. Mode quasi final par l'API Meshy (image vers modèle texturé), sur clé et accord de l'utilisateur.
---

# Forge 3D de prototypage de jeu

## Quand
Dès qu'il faut un modèle 3D réel, et pas une image : un asset de jeu, un objet pour une maquette, une pièce à imprimer, un décor. L'entrée est une description, une image de référence, ou les deux.

`forge` : `cargo run -q --release --manifest-path "${CLAUDE_SKILL_DIR}/Cargo.toml" --` (outil Rust, compilé au premier appel). Il faut Blender 4.2 ou plus, dans le PATH ou dans `FORGE_BLENDER`. Travaille dans un dossier temporaire, puis livre dans le dossier indiqué par l'utilisateur, par défaut `modeles/<sujet>/`.

## Trois modes
- **CAO** (`forge cao`, gratuit, local) : pour une pièce mécanique, un support, un boîtier, une pièce à usiner ou à imprimer. La pièce s'écrit en millimètres, comme un arbre de construction ; un noyau B-rep en Rust (truck) la calcule exactement et la forge en sort un `.step` pour les logiciels de CAO et la fabrication, un `.stl` pour l'impression, ses cotes, son volume et sa masse, puis la planche. Voir « Mode CAO ».
- **Prototype** (`forge construit`, gratuit, local) : la scène se décrit en formes, comme ci-dessous. C'est le mode par défaut, et le mode final des objets durs et des décors.
- **Quasi final** (`forge meshy`, payant) : pour un personnage ou une créature, l'API Meshy fait 90 % du travail. Elle tire de l'image un modèle texturé (PBR) ; la forge l'importe, le met à la hauteur réelle, le pose au sol, le rend à côté de la référence et contrôle son budget. Tu fais les 10 % restants dans la scène écrite à côté (`<nom>-scene.json`, forme `importe`) : `decimation` au budget, `sculpte` pour corriger une masse, nouveaux objets pour l'équipement, puis `forge construit` sur cette scène.

  ```bash
  forge meshy reference.png --sortie <d> --hauteur 1.2 --budget 20000 [--modele propre --polygones 15000] [--pose a] --angle-reference 30,10
  ```

  - `--modele standard` (Meshy 7.5, le plus fidèle) ou `propre` (topologie nette, 30 000 faces au plus, mieux pour un moteur de jeu) ; `--pose a` ou `t` pour un personnage à animer ; `--sans-texture` pour une forme seule.
  - La clé vient de `MESHY_API_KEY` (jamais dans un fichier ni dans le chat). L'API demande une offre payante (Pro ou plus) et chaque tâche consomme des crédits : **une génération n'a lieu qu'après le « oui » de l'utilisateur**, une image à la fois. Sans clé, la commande refuse et tu restes en prototype.
  - Si la forge s'arrête pendant l'attente, `--reprend <tâche>` récupère le modèle sans payer une seconde fois (l'identifiant est affiché et noté dans `<d>/<nom>-meshy.json`).
  - Un modèle obtenu sur l'offre gratuite du site est sous licence CC BY 4.0 (attribution obligatoire) ; avec une offre payante, il est privé. Un `.glb` téléchargé à la main s'importe de la même façon (forme `importe`).
  - Un modèle Meshy se rigue comme un prototype : ajoute `"squelette": "humanoide"` à `<nom>-scene.json` (voir « Squelette et animations de test »).

### Brancher la clé Meshy
La forge lit la clé dans la variable d'environnement `MESHY_API_KEY` de la session qui la lance, et nulle part ailleurs. C'est l'utilisateur qui la pose, jamais l'agent :

1. Offre Pro ou plus sur https://www.meshy.ai/settings/subscription (l'offre gratuite n'ouvre pas l'API).
2. Clé créée sur https://www.meshy.ai/settings/api (elle commence par `msy_`). Elle ne se colle ni dans le chat, ni dans un fichier du dépôt.
3. Dans le terminal, avant de lancer la session : `export MESHY_API_KEY='msy_…'`, puis `./run.sh`. Pour la garder d'une fois sur l'autre, la même ligne `export` va dans `~/.bashrc` (fichier personnel, hors dépôt).
4. Vérification sans dépense : `forge meshy` sans clé refuse et explique où la créer ; avec une clé refusée, Meshy répond 401 et la forge le dit.

L'agent ne lit, n'affiche ni ne recopie jamais la clé : il vérifie seulement que la commande ne refuse pas.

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
   - Pour un être vivant (personnage, animal, créature), repère les masses d'un seul tenant : crâne avec joues et museau, torse avec bassin, bras avec main. Chacune se **modélise en `sections`**, mesurées sur la référence, puis se modèle au `sculpte`. Jamais en sphères et cônes simplement posés les uns sur les autres : des formes collées trahissent tout de suite le travail généré.
   - **Mesurer avant d'écrire.** Sur la référence de face et de profil, relève pour chaque masse 4 à 8 hauteurs clés (menton, joues, yeux, front, sommet ; bassin, taille, poitrine, épaules) et, à chacune, la demi-largeur (`rx`), la profondeur vers l'avant (`ry_avant`) et vers l'arrière (`ry_arriere`). Exprime les proportions en têtes : un personnage stylisé « chibi » fait 2 à 3 têtes de haut, un héros réaliste 7 à 8. Note ces mesures dans un tableau avant la scène.
3. **Scène.** Écris `scene.json` (format ci-dessous), puis lance `forge verifie scene.json`. Corrige jusqu'à « scène conforme ».
4. **Premier jet rapide.** Lance `forge construit scene.json --sortie <d> --moteur apercu --taille 512`, avec `--reference image.png` si tu as une image et `--angle-reference azimut,elevation` (l'angle sous lequel la référence est vue : 0,0 de face, 90,0 de profil droit, 30,10 de trois-quarts légèrement au-dessus). Ouvre la planche (`<d>/<nom>-planche.png`) avec Read : la référence est la première case, la vue prise sous son angle la deuxième, pour comparer case à case ; puis les vues trois-quarts, face, profil et dessus, et les gros plans. La console donne les 10 objets les plus lourds en triangles.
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
| `sections` | Le loft, cœur de la modélisation organique. `sections` [{`z` ou `centre` [x, y, z], `rx`, `ry` ou `ry_avant` + `ry_arriere`, `exposant`}…] reliées par une spline lisse (`pas` 4 anneaux entre deux sections, `segments` 24 autour). `rx` est la demi-largeur, `ry_avant` la profondeur vers l'avant (−y), `ry_arriere` vers l'arrière ; `exposant` 2 = ovale, 3 à 4 = carré arrondi (torse, botte), 1,2 à 1,6 = pincé. `orientation` : `"chemin"` (défaut, sections perpendiculaires à la ligne des centres : membre, cou penché, queue) ou `"horizontale"` (tranches à z constant : tête, buste vus de face) ; `lateral` [x, y, z] fixe la direction de `rx` (défaut [1, 0, 0]). `bouchons` : `"rond"` (défaut), `"plat"`, `"pointe"`, `"ouvert"`, ou deux valeurs [début, fin] ; un bouchon rond s'arrondit sur le rayon de la dernière section, donc fais-la assez large. `ferme: true` boucle la dernière section sur la première : ceinture, écharpe, col, bracelet (au moins 3 sections, `lateral` [0, 0, 1] pour un anneau couché). Pour un crâne, un torse, un membre, une botte, un museau |
| `meche` | `chemin` [[x, y, z]…] (courbe lissée qui passe par les points) ; `rayons` [début, fin] ou un rayon par point, 0 = pointe ; `aplati` de 0,05 à 1 écrase la section dans la direction `haut` [x, y, z] (par défaut [0, 0, 1]) ; `segments` autour (12). Pour les mèches de fourrure et les touffes (rayons [0,03, 0], aplati 0,4), les oreilles larges (rayons [0,09, 0,08, 0], aplati 0,3, `haut` vers l'avant), la queue en panache (rayons [0,03, 0,07, 0,08, 0]), les cornes, griffes, pétales et flammes. Une collerette, c'est 10 à 20 mèches en éventail, jamais des cônes fusionnés |
| `metaboules` | `boules` [{position, rayon, taille?}] ; `resolution`. Pour les formes organiques douces : flammes, nuages, créatures stylisées, gouttes |
| `maillage` | `sommets` et `faces`, quand aucune forme ne convient |
| `importe` | `fichier` (.glb, .gltf ou .stl de `forge cao`, relatif à la scène), `hauteur` en mètres facultative : le modèle est fusionné en un objet, centré, posé au sol, ses matières gardées (sauf si `materiau` est donné) ; lissé à 60° par défaut |

**Commun à tous les objets** :
- `position`, `rotation`, `materiau`, `segments` (de 3 à 256) ;
- `lisse` : `true` lisse à 30°, `false` donne des faces plates, et un nombre est l'angle de lissage ;
- `decale` : déplace la géométrie par rapport à l'origine de l'objet, ce qui sert de pivot ;
- `parent` : la position devient relative à ce parent ;
- `zones` : des zones de couleur peintes sur la surface, sans géométrie ajoutée : taches de pelage, joues rosées, museau clair, marques d'oreilles, bout de queue, salissures. Chaque zone : `couleur` `"#rrggbb"`, `centre` [x, y, z] en coordonnées de la scène, `rayon` ou `taille` [x, y, z] (les demi-axes d'un ellipsoïde), `douceur` de 0 à 1 (bord net à fondu, 0,15 par défaut), `bruit` de 0 à 1 (bord déchiré, 0,3 à 0,6 pour une tache de pelage). Jusqu'à 24 par objet ; elles suivent l'objet après une `fusion`. Ne pose jamais une tache en volume : elle ressortirait comme une bosse ;
- `outil: true` : objet invisible et non exporté, qui sert de forme de coupe aux booléens ;
- `os` : avec un `squelette`, l'os que l'objet suit, ou `"auto"` (voir ci-dessous).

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
| `sculpte` | `coups` [{`centre` [x, y, z] dans la scène, `rayon`, `force`, `mode`, `direction`?, `miroir`?}…], jusqu'à 64, appliqués sur le maillage tel que la pile l'a fait jusque-là : mets une `subdivision` avant pour un modelé fin. Modes : `gonfle` et `creuse` (le long de la surface, `force` en mètres : joues, arcades, orbites pour encastrer les yeux, narines), `tire` (le long de `direction`, `force` en mètres : museau, menton, pointe de nez, ventre), `aplatit` (vers le plan moyen ou de normale `direction`, `force` de 0 à 1 : front, joue plate, semelle), `pince` (resserre vers le centre, `force` de 0 à 1 : arête de nez, pli de tissu, couture). `miroir: true` répète le coup en x opposé (symétrie gauche/droite). La pile précédente est appliquée : place `sculpte` après la `subdivision` et la `fusion`, avant `miroir` si tu en mets un |
| `fusion` | `objets` : les parties (des outils, `"outil": true`) fondues dans cet objet ; `voxel` : la finesse, environ l'étendue de l'objet divisée par 100 ; `lissage` : de 0 à 60 passes (8 par défaut), qui arrondissent les jonctions comme un congé de sculpteur. Pour tout volume organique : tête et oreilles, corps et membres, racines, pâte. Suis-la d'une `decimation` (0,2 à 0,3) pour tenir le budget |

**Matériaux PBR** :
- `couleur` ;
- `rugosite` : métal poli 0,1 à 0,3, plastique 0,4, bois 0,6, pierre ou tissu 0,8 à 0,95 ;
- `metal` : 0 ou 1, rarement entre les deux ;
- `transmission` à 1 avec un `alpha` bas pour le verre ;
- `emission` et `force_emission` pour une lampe ou une flamme ;
- `velours` de 0 à 1 : le reflet doux d'une fourrure, d'un tissu ou d'un feutre ;
- `sous_surface` de 0 à 1 : la lumière qui traverse la peau, la cire ou une feuille (0,1 à 0,3) ;
- `variation` de 0 à 0,6 : la teinte qui varie à la surface, pour qu'aucune matière ne soit un aplat (0,05 à 0,2) ;
- `relief` de 0 à 1 : un grain de surface (cuir, pierre, bois, métal martelé) ;
- `motif` (`nuages`, `voronoi`, ou `fibres` pour le bois, le cuir tanné et la fourrure peignée) et `echelle_motif` en mètres, pour la variation et le relief.

La variation, le relief, le velours, la sous-surface et les `zones` se voient au rendu. À l'export, les `zones` sont cuites en couleurs de sommets (`COLOR_0` en glTF, lu par Godot, Unity, Unreal et Bevy) : leur netteté suit la densité du maillage, donc une subdivision ou une fusion avant. Les autres effets de matière (variation, relief) ne sont pas cuits : dis-le à la livraison.

**Rendu** (`rendu`) :
- `studio` (par défaut `true`) : un fond de studio sans angle reçoit l'ombre portée, et l'éclairage tourne avec chaque vue (clé chaude, débouché froid, contre-jour). Chaque vue est cadrée au plus juste : le modèle remplit 82 % de l'image. Avec `false`, les vues sont détourées (fond transparent, `sol` pour une ombre) ;
- `fond` et `ambiance` en `"#rrggbb"` : une teinte claire et chaude (`"#e9dcc8"`) sert à peu près tout ;
- `contour` : `true` dessine le trait de silhouette du modèle, pour un style illustré ou cel-shading proche d'une référence dessinée ;
- `tonalite` : `"fidele"` (par défaut) rend chaque couleur de base telle que choisie, pour coller à une palette ou à une référence ; `"cinema"` (AgX) adoucit les hautes lumières d'une scène réaliste, mais pâlit les couleurs vives dès qu'elles sont trop éclairées ;
- `gros_plans` : jusqu'à 6 vues de contrôle [{`centre` [x, y, z], `taille` (la largeur montrée, en mètres), `azimut` (0 = face), `elevation` (4 par défaut)}], ajoutées à la planche : visage, mains, boucle de ceinture ;
- `angle_reference` : [azimut, elevation] de la référence (comme `--angle-reference`, qui a priorité) ;
- `exposition` : de -4 à 4 diaphragmes (0 par défaut). Si les couleurs vives sortent pâles ou pastel, baisse-la (-0,5 ou -1) au lieu de foncer les couleurs de base : elles doivent rester celles de la palette, pour l'export.

L'éclairage studio par défaut est étalonné : la face éclairée d'une matière mate rend sa couleur de base. Tes propres `lumieres` ne le sont pas : compare la couleur rendue à la couleur voulue et règle `exposition`.

**Lumières** : sans `lumieres`, un éclairage studio à trois points est calé sur la taille du modèle. Sinon, chaque lumière se décrit ainsi : `{type: soleil|point|zone|spot, puissance (W), position, cible ou rotation, couleur, taille}`.

## Exigence de niveau pro
- **Proportions avant détails.** Une silhouette juste avec peu de détails vaut mieux qu'un objet détaillé mal proportionné. Vérifie les cotes avec `cotes`, et compare la vue de face et la vue de profil à la référence.
- **Biseaux, épaisseurs, jeux.** Un objet réel a des arêtes adoucies, des parois épaisses et des pièces séparées par un léger jeu. Un modèle sans biseau trahit tout de suite le travail généré.
- **Matières crédibles.** Utilise trois à cinq matériaux, pas plus. Fais contraster les rugosités, et choisis les valeurs de métal franchement. Aucune matière en aplat : donne une `variation` à chacune, du `velours` aux fourrures et aux tissus, du `relief` au cuir, au bois et à la pierre.
- **Volumes vivants d'un seul tenant.** Un personnage ou un animal se construit en masses modélisées (`sections` mesurées, `sculpte`), fondues entre elles si besoin (`fusion`), puis se détaille par-dessus : yeux encastrés dans des orbites creusées, bouche, équipement. Les formes effilées et courbes (oreilles, mèches, queue) sont des `meche`, laissées hors de la fusion pour garder leur pointe ; les motifs du pelage sont des `zones`. Pour une référence dessinée, active `contour`.
- **Rendu final en Cycles.** Le rendu final se fait avec `--moteur cycles --echantillons 96` (une carte graphique suffit, environ 15 s par vue). L'aperçu sert seulement aux tours de fidélité.
- **Budget tenu, polygones où ils se voient.** Mets des segments sur les courbes visibles et peu sur les faces plates. Ajoute `decimation` si le rapport dépasse le budget.
- **Asset propre.** Garde une origine à la base, l'échelle réelle et un nom par objet. Ne laisse aucune face dégénérée. Avec `"imprimable": true`, aucune arête ouverte n'est tolérée.

## Squelette et animations de test
Pour voir un personnage bouger dans le moteur avant l'asset final. Le rig est volontairement « bancal » : chaque pièce suit un os d'un bloc, comme un jouet articulé. Il suffit pour juger silhouette, proportions et lecture en mouvement ; un rig de production (poids fins, contrôleurs, IK) reste le travail d'un rigger.

```json
"squelette": "humanoide"
"squelette": {"modele": "quadrupede", "os": [{"nom": "oreille.G", "tete": [0.05, -0.3, 0.7], "queue": [0.07, -0.3, 0.8], "parent": "tete"}], "animations": true, "pose_test": true}
```

- `modele` : `humanoide` (bassin, torse, tete, bras_haut/bras_bas, cuisse/jambe, côtés `.G` et `.D`) ou `quadrupede` (bassin, torse, cou, tete, queue, patte_av_haut/bas, patte_ar_haut/bas). Les os se placent tout seuls d'après le modèle, qui regarde vers -Y (vue de face) et a la gauche du personnage en +X. Bras le long du corps, ou écartés en T ou en A.
- `os` : des os ajoutés à la main (`tete` et `queue` en mètres, `parent` facultatif) ; un nom déjà pris par le modèle le déplace. Sans `modele`, seuls ces os existent.
- Attache de chaque objet : sans `os`, l'os le plus proche de son volume (une jambe d'un seul bloc suit la cuisse, un tibia seul suit le tibia) ; un enfant (`parent`) suit son parent. `"os": "bras_haut.G"` l'impose. Un maillage d'un seul tenant (forme `importe`, `fusion`, `remaillage`) se pèse tout seul (`"auto"`) entre les os voisins : le tronc compte comme épais, un membre comme fin.
- `animations` (vrai par défaut) : « respiration » (2 s, en boucle) et « marche » (1 s, en boucle), dans le `.glb` et le `.fbx`. Un os absent est simplement ignoré.
- `pose_test` (vrai par défaut) : une vue `pose-test` de trois quarts sur la planche, bras levés, coude et genou pliés, tête tournée. Une pièce qui se détache, un poignet qui s'étire ou un flanc qui suit le bras se voient là.
- Le rapport donne `squelette.attaches` : l'os suivi par chaque objet. Une attache fausse se corrige par `os` sur l'objet.

## Mode CAO : pièces aux cotes
```bash
forge cao piece.json --sortie <d> [--sans-rendu] [--vues …] [--moteur …] [--taille …]
```
La pièce, en millimètres (Z vers le haut) :
```json
{"nom": "bride", "densite": 7.85, "cotes": [120, 120, 40],
 "materiau": {"couleur": "#7d8c99", "rugosite": 0.4, "metal": 0},
 "corps": {"difference": [
   {"union": [{"forme": "cylindre", "diametre": 120, "hauteur": 12},
              {"forme": "cylindre", "diametre": 60, "hauteur": 29, "position": [0, 0, 11]}]},
   {"forme": "cylindre", "diametre": 36, "hauteur": 50, "position": [0, 0, -5]},
   {"forme": "cylindre", "diametre": 11, "hauteur": 20, "position": [45, 0, -4], "repete": {"nombre": 6, "angle": 360}}]}}
```
- **Formes** : `boite` (`taille` [x, y, z], centrée en X et Y, de z = 0 à z), `cylindre` (`rayon` ou `diametre`, `hauteur`), `cone` (`rayon`, `rayon_haut` ≥ 0, `hauteur`), `sphere` (`rayon`), `tore` (`rayons` [R, r]), `extrusion` (esquisse `points` [[x, y]…] dans le plan XY, montée de `hauteur`), `revolution` (profil `points` [[r, z]…] tourné autour de Z, `angle` 360 par défaut). Dans une esquisse, un point peut être un arc `{"par": [x, y], "vers": [x, y]}` qui part du point précédent ; un arc final qui revient au premier point referme l'esquisse.
- **Opérations** : `{"union": […]}`, `{"difference": [pièce, outil, outil…]}`, `{"intersection": […]}`, imbriquées à volonté.
- **Sur tout nœud** : `position` [x, y, z], `rotation` [rx, ry, rz] en degrés (X, puis Y, puis Z, autour de l'origine, avant la position) ; `repete` `{"nombre": n, "pas": [dx, dy, dz]}` (en ligne) ou `{"nombre": n, "angle": 360}` (en couronne autour de Z). Les copies comptent comme autant d'éléments de l'opération parente : six perçages en un seul nœud.
- **Pièce** : `cotes` [x, y, z] contrôlées à 0,01 mm près (plus la tolérance du maillage), `densite` en g/cm³ (donne la masse), `tolerance` du maillage en mm (0,02 par défaut), `materiau` pour la planche (gris clair mat par défaut).
- **Sorties** : `<nom>.step` (solide B-rep exact), `<nom>.stl` (binaire, en mm), `<nom>-cao.json` (encombrement, volume, surface, masse, faces, triangles, arêtes ouvertes, tolérance retenue pour les booléens, défauts), puis `<nom>-scene.json` et la planche du pipeline habituel. `--sans-rendu` s'arrête aux trois premiers fichiers. Le `.stl` sert aussi à placer la pièce dans une scène (forme `importe`).
- **Règle d'or des booléens** : jamais deux faces confondues. Un outil de `difference` dépasse la pièce d'au moins 0,1 mm (un trou traversant part de z = -1 et monte plus haut que la pièce) ; une pièce ajoutée par `union` entre d'au moins 0,1 mm dans l'autre. Le noyau essaie plusieurs tolérances (0,05 à 0,4 mm) et le rapport dit laquelle a servi ; s'il échoue, le message donne le nœud fautif.
- Préfère `cylindre` (extrusion d'un cercle) à une `revolution` pour un simple cylindre : il passe mieux dans les booléens. Pour un arbre étagé, une `revolution` d'un profil qui longe l'axe convient.
- Pas de congés ni de chanfreins natifs : un chanfrein se fait par une `revolution` ou une `extrusion` de son profil, un congé par un arc dans l'esquisse. Pas de filetage réel : on modélise le diamètre nominal et on le note.

## Limites, à dire franchement
- Ce qui se décompose en volumes est bien reproduit : objets manufacturés, mobilier, architecture, accessoires, armes de jeu stylisées, véhicules simples.
- Un visage ou un animal réaliste, ou un tissu drapé, reste une approximation, et il faut le dire avant de commencer.
- Le mode CAO fait des pièces prismatiques et de révolution exactes, pas un logiciel de CAO paramétrique complet (ni assemblages, ni contraintes, ni mise en plan). Dans le `.step`, une intersection entre deux surfaces courbes est approchée à la tolérance retenue, donnée dans le rapport.
- Pour les personnages et les créatures, la forge sert au prototype (silhouette, proportions, lecture en jeu), pas à l'asset final : un modèle construit par description reste raide face à une référence dessinée. Pour l'asset final, passe au mode quasi final (`forge meshy`) ou à un sculpteur : propose-le sans l'engager. Les objets durs et les décors (armes, boucliers, lanternes, meubles, bâtiments) peuvent être finaux. Une dépense n'a lieu qu'après le « oui » de l'utilisateur, et aucune clé ne s'écrit dans un fichier.

## Garde-fous
- Ne reproduis aucun personnage, logo, produit de marque ni design protégé d'un tiers : une référence sert d'inspiration de style, pas de modèle à copier.
- Aucune personne réelle reconnaissable.
- L'agent ne publie ni ne vend rien : il livre les fichiers, et l'utilisateur décide de leur usage.
