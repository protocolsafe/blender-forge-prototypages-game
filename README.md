# blender-forge-prototypages-game

Prototypes de jeu 3D dans Blender (modèle, squelette, animations de test) et pièces en CAO par le code. / 3D game prototypes in Blender (model, skeleton, test animations) and CAD parts written as code.

**[Français](#français) · [English](#english)** — par / by [Protocol Safe](https://www.protocol-safe.fr), licence MIT.

---

## Français

Une skill [Claude Code](https://claude.com/claude-code) pour **prototyper des assets de jeu 3D dans Blender** à partir d'une description ou d'une image de référence. L'agent décrit le modèle en volumes, matériaux et modificateurs dans un JSON ; l'outil Rust `forge` vérifie la scène, construit le modèle avec Blender sans fenêtre, lui pose au besoin un squelette avec deux animations de test, l'exporte, le rend sous plusieurs angles et contrôle le résultat.

### Exemples de prototypage

![Gobelin chibi prototypé avec la forge](exemples/gobelin-planche.jpg)

*Gobelin chibi : 59 pièces, 29 936 triangles, squelette de 11 os, rendu Cycles avec contour. Au centre, la vue « pose de test » : le squelette plie bras, genoux et tête.*

**Un personnage riggé, prêt à bouger dans le moteur.** La tête, la tunique et le bonnet sont des `sections` (des coupes successives, comme un potier) ; les oreilles et les doigts des `meche` (un tube qui s'effile le long d'un chemin) ; le fer de la hache un `profil` extrudé. Une ligne suffit pour le squelette. Extrait de la scène (matériaux omis) :

```json
{
  "nom": "Gobelin chibi",
  "budget_triangles": 35000,
  "cotes": {"z": 0.96, "tolerance": 0.1},
  "squelette": "humanoide",
  "rendu": {"contour": true},
  "objets": [
    {"nom": "tete", "forme": "sections", "materiau": "peau", "sections": [
      {"z": 0.45, "rx": 0.07, "ry_avant": 0.06, "ry_arriere": 0.05},
      {"z": 0.55, "rx": 0.2, "ry_avant": 0.165, "ry_arriere": 0.15},
      {"z": 0.7, "rx": 0.19, "ry_avant": 0.15, "ry_arriere": 0.14}]},
    {"nom": "oreille.G", "forme": "meche", "materiau": "peau",
     "chemin": [[0.17, 0.01, 0.62], [0.31, 0.05, 0.68], [0.45, 0.085, 0.675]], "rayons": [0.06, 0.05, 0.0], "os": "tete"},
    {"nom": "fer_hache", "forme": "profil", "materiau": "metal",
     "points": [[0.06, 0.04], [-0.13, 0.04], [-0.07, -0.12]], "profondeur": 0.026, "position": [-0.25, -0.05, 0.4]}
  ]
}
```

Le `.glb` sort avec les animations « respiration » et « marche ». Le rapport dit quel os suit chaque pièce ; une attache fausse se corrige par `"os": "<nom>"` sur la pièce.

![Chaumière médiévale prototypée avec la forge](exemples/chaumiere-planche.jpg)

*Chaumière médiévale : 570 pièces, 54 560 triangles, 10,95 × 8,27 × 7,95 m, rendu Cycles. Vues de trois-quarts, de face, de profil et de dessus, puis gros plans sur la porte, la fenêtre et le faîtage, et un dernier angle de trois-quarts.*

**Un décor de jeu complet, à la bonne échelle.** Pas de squelette ici : un bâtiment de colombages et de torchis sur un soubassement de pierre, toit de chaume avec faîtage tressé en noisetier, cheminée de pierre et ses pots en terre cuite, porte en planches et pentures de fer, fenêtres à petits carreaux, volets, jardinière fleurie, banc, tonneau et bûches. Presque tout est en `cube` biseauté (476 cubes, 405 biseaux) : un léger biseau sur chaque pièce suffit à passer de la primitive à l'objet. Douze matériaux PBR (pierre, mortier, torchis, bois, planche, chaume, noisetier, fer, verre, terre cuite, fleur, feuille) et une hauteur contrôlée par la forge (7,95 m, à 5 cm près).

**Une créature à quatre pattes, en blocs, pour tester une silhouette en jeu** : un corps, une tête, quatre pattes et une queue en `cube` et `cylindre`, plus `"squelette": "quadrupede"`. En une minute, elle marche dans le moteur, à la bonne échelle.

**Un accessoire ou un décor final** : la lanterne d'[`exemple-scene.json`](exemple-scene.json) (7 pièces, biseaux, verre, réseau circulaire de montants). Objets durs, armes, meubles et bâtiments n'ont pas besoin d'un autre outil.

**Un personnage quasi final** à partir d'une image : `forge meshy` (voir plus bas) produit un modèle texturé, que la forge importe et que l'on rigue de la même façon.

### Pièces en CAO, écrites comme du code

`forge cao` construit une pièce mécanique décrite en millimètres : boîtes, cylindres, cônes, sphères, tores, esquisses extrudées (segments et arcs), profils de révolution, unions, différences, intersections et répétitions en ligne ou en couronne. Un noyau B-rep en Rust ([truck](https://github.com/ricosjp/truck)) calcule le solide exact. La forge écrit un `.step` (ouvrable dans FreeCAD, Fusion, SolidWorks…, et pour l'usinage), un `.stl` pour l'impression 3D, un rapport de cotes, volume et masse, puis la planche.

![Bride à six perçages et rainure de clavette, construite par forge cao](exemples/cao/bride-planche.jpg)

![Arbre étagé avec méplat, construit par forge cao](exemples/cao/arbre-planche.jpg)

Les deux pièces viennent de [`exemples/cao/bride.json`](exemples/cao/bride.json) et [`exemples/cao/arbre.json`](exemples/cao/arbre.json) :

```bash
forge cao exemples/cao/bride.json --sortie /tmp/bride
# bride : 120.00 × 120.00 × 40.00 mm, volume 166.3 cm³, masse 1305.6 g, 33 faces B-rep, 53256 triangles
```

### Ce qu'elle fait

1. **Brief** : usage (jeu, rendu, impression 3D), style, cotes réelles, budget de triangles.
2. **Lecture de la référence**, si une image est fournie : silhouette, proportions, matières, découpage en volumes.
3. **Scène** `scene.json` : 15 formes (dont sections, mèche, profil extrudé, révolution, tube, métaboules, import de .glb), 14 modificateurs (sculpte, biseau, booléen, réseau, miroir, déformation…) et des matériaux PBR, vérifiée par `forge verifie`.
4. **Construction** avec `forge construit` : un `.blend` modifiable, des exports `.glb`, `.fbx`, `.obj` ou `.stl`, des rendus EEVEE ou Cycles sous plusieurs angles, une planche à côté de la référence et un rapport mesuré.
5. **Squelette de prototype** (`"squelette": "humanoide"` ou `"quadrupede"`, ou des os donnés à la main) : les os se placent d'après le modèle, chaque pièce suit son os (ou se pèse toute seule si le maillage est d'un seul tenant), une vue `pose-test` montre le modèle plié, et le `.glb` reçoit les animations « respiration » et « marche ».
6. **Boucle de fidélité et contrôle** : l'agent compare la planche à la référence et corrige ; la forge contrôle budget, cotes, faces dégénérées et arêtes ouvertes.

Trois modes :
- **CAO** (`forge cao`) : une pièce aux cotes exactes, exportée en STEP et STL, en local ;
- **prototype** (`forge construit`) : tout se construit en local, sans service extérieur ;
- **quasi final** (`forge meshy`) : l'API [Meshy](https://www.meshy.ai) (payante) tire d'une image un modèle texturé ; la forge l'importe, le met à l'échelle, le rend à côté de la référence et le contrôle, puis l'agent le retouche dans la scène.

### Installer

```bash
git clone https://github.com/protocolsafe/blender-forge-prototypages-game ~/.claude/skills/blender-forge-prototypages-game
```

Il faut Rust (`cargo`) pour compiler `forge` au premier appel, et Blender 4.2 ou plus, dans le PATH ou indiqué par `FORGE_BLENDER`. Blender se lance avec `--factory-startup --offline-mode` : aucun module de l'utilisateur, aucun accès réseau. Seule la commande `meshy` appelle le réseau (api.meshy.ai), et seulement quand on la lance.

### La clé Meshy

`forge meshy` lit la clé dans la variable d'environnement `MESHY_API_KEY`, nulle part ailleurs :

1. offre Pro ou plus sur meshy.ai (l'API n'est pas ouverte à l'offre gratuite) ;
2. clé créée sur https://www.meshy.ai/settings/api ;
3. `export MESHY_API_KEY='msy_…'` dans le terminal qui lance Claude Code, ou cette ligne dans `~/.bashrc` (fichier personnel, hors dépôt).

Jamais dans un fichier du dépôt ni dans une conversation. Sans clé, la commande refuse et explique où la créer.

### L'outil seul

```bash
cargo run -q --release -- verifie exemple-scene.json
cargo run -q --release -- construit exemple-scene.json --sortie lanterne --formats glb,stl
cargo run -q --release -- construit gobelin.json --sortie gobelin --moteur cycles --echantillons 128
cargo run -q --release -- meshy personnage.png --sortie heros --hauteur 1.7 --budget 20000
cargo run -q --release -- script   # le programme Blender embarqué, pour relecture
```

Codes de sortie : 0 conforme, 1 défaut trouvé, 2 scène refusée ou échec de Blender. Le seul code Python est le programme que `forge` embarque (`src/blender.py.txt`) et donne à `blender -b` avec la scène déjà vérifiée : Blender ne se pilote qu'en Python.

### Limites

Objets manufacturés, mobilier, architecture et accessoires de jeu sont bien reproduits. Un visage, un animal réaliste ou un tissu drapé restent une approximation, que l'agent annonce avant de commencer. Le squelette est un squelette de prototype : pièces rigides ou poids automatiques simples, deux modèles (humanoïde, quadrupède), sans contrôleurs ni IK. Le mode CAO n'est pas un logiciel de CAO paramétrique complet : pas de congés ni de chanfreins natifs (on les dessine dans l'esquisse), pas d'assemblages ni de mise en plan, et deux faces d'une opération ne doivent jamais être confondues (l'outil dépasse d'au moins 0,1 mm).

### Garde-fous

- Aucun personnage, logo ni design protégé de tiers n'est copié, et aucune personne réelle reconnaissable n'est modélisée.
- Pas de service payant sans l'accord de l'utilisateur. La clé Meshy n'est jamais affichée, écrite ni envoyée ailleurs qu'à l'API.
- L'agent ne publie ni ne vend rien : il livre les fichiers.

---

## English

A [Claude Code](https://claude.com/claude-code) skill to **prototype 3D game assets in Blender** from a description or a reference image. The agent describes the model as volumes, materials and modifiers in a JSON file; the Rust tool `forge` checks the scene, builds the model with headless Blender, optionally gives it a skeleton with two test animations, exports it, renders it from several angles and checks the result.

The scene format and the tool's messages are in French (`forme`, `materiau`, `squelette`…).

### Prototyping examples

![Chibi goblin prototyped with the forge](exemples/gobelin-planche.jpg)

*Chibi goblin: 59 parts, 29,936 triangles, an 11-bone skeleton, Cycles render with outline. Centre: the "pose test" view, where the skeleton bends arms, knees and head.*

**A rigged character, ready to move in the engine.** Head, tunic and hat are `sections` (successive cross-sections, like a potter); ears and fingers are `meche` (a tube tapering along a path); the axe head is an extruded `profil`. One line adds the skeleton. Scene excerpt (materials left out):

```json
{
  "nom": "Gobelin chibi",
  "budget_triangles": 35000,
  "cotes": {"z": 0.96, "tolerance": 0.1},
  "squelette": "humanoide",
  "rendu": {"contour": true},
  "objets": [
    {"nom": "tete", "forme": "sections", "materiau": "peau", "sections": [
      {"z": 0.45, "rx": 0.07, "ry_avant": 0.06, "ry_arriere": 0.05},
      {"z": 0.55, "rx": 0.2, "ry_avant": 0.165, "ry_arriere": 0.15},
      {"z": 0.7, "rx": 0.19, "ry_avant": 0.15, "ry_arriere": 0.14}]},
    {"nom": "oreille.G", "forme": "meche", "materiau": "peau",
     "chemin": [[0.17, 0.01, 0.62], [0.31, 0.05, 0.68], [0.45, 0.085, 0.675]], "rayons": [0.06, 0.05, 0.0], "os": "tete"},
    {"nom": "fer_hache", "forme": "profil", "materiau": "metal",
     "points": [[0.06, 0.04], [-0.13, 0.04], [-0.07, -0.12]], "profondeur": 0.026, "position": [-0.25, -0.05, 0.4]}
  ]
}
```

The `.glb` comes out with "respiration" (breathing) and "marche" (walk) animations. The report says which bone each part follows; a wrong one is fixed with `"os": "<bone>"` on the part.

![Medieval thatched cottage prototyped with the forge](exemples/chaumiere-planche.jpg)

*Medieval thatched cottage: 570 parts, 54,560 triangles, 10.95 × 8.27 × 7.95 m, Cycles render. Three-quarter, front, side and top views, then close-ups of the door, window and ridge, and a last three-quarter angle.*

**A complete game set piece, at real scale.** No skeleton here: a half-timbered, wattle-and-daub building on a stone base, a thatched roof with a woven hazel ridge, a stone chimney with terracotta pots, a plank door with iron hinges, small-paned windows, shutters, a flower box, a bench, a barrel and logs. Almost everything is a bevelled `cube` (476 cubes, 405 bevels): a slight bevel on each part is enough to turn a primitive into an object. Twelve PBR materials (stone, mortar, daub, wood, plank, thatch, hazel, iron, glass, terracotta, flower, leaf) and a height checked by the forge (7.95 m, within 5 cm).

**A four-legged creature made of blocks, to test a silhouette in game**: body, head, four legs and a tail as `cube` and `cylindre`, plus `"squelette": "quadrupede"`. In a minute it walks in the engine, at the right scale.

**A final prop or set piece**: the lantern in [`exemple-scene.json`](exemple-scene.json) (7 parts, bevels, glass, circular array of posts). Hard-surface objects, weapons, furniture and buildings don't need another tool.

**A near-final character** from an image: `forge meshy` (below) produces a textured model that the forge imports and that is rigged the same way.

### CAD parts, written as code

`forge cao` builds a mechanical part described in millimetres: boxes, cylinders, cones, spheres, tori, extruded sketches (lines and arcs), lathe profiles, unions, differences, intersections, and linear or circular patterns. A Rust B-rep kernel ([truck](https://github.com/ricosjp/truck)) computes the exact solid. The forge writes a `.step` file (opens in FreeCAD, Fusion, SolidWorks…, and for machining), a `.stl` for 3D printing, a report with dimensions, volume and mass, then the contact sheet.

![Flange with six holes and a keyway, built by forge cao](exemples/cao/bride-planche.jpg)

![Stepped shaft with a flat, built by forge cao](exemples/cao/arbre-planche.jpg)

Both parts come from [`exemples/cao/bride.json`](exemples/cao/bride.json) and [`exemples/cao/arbre.json`](exemples/cao/arbre.json):

```bash
forge cao exemples/cao/bride.json --sortie /tmp/bride
# bride : 120.00 × 120.00 × 40.00 mm, volume 166.3 cm³, masse 1305.6 g, 33 faces B-rep, 53256 triangles
```

### What it does

1. **Brief**: use (game, render, 3D print), style, real dimensions, triangle budget.
2. **Reference reading**, if an image is given: silhouette, proportions, materials, split into volumes.
3. **Scene** `scene.json`: 15 shapes (cross-sections, strand, extruded profile, lathe, tube, metaballs, .glb import…), 14 modifiers (sculpt, bevel, boolean, array, mirror, deform…) and PBR materials, checked by `forge verifie`.
4. **Build** with `forge construit`: an editable `.blend`, `.glb`, `.fbx`, `.obj` or `.stl` exports, EEVEE or Cycles renders from several angles, a contact sheet next to the reference, and a measured report.
5. **Prototype skeleton** (`"squelette": "humanoide"` or `"quadrupede"`, or hand-placed bones): bones are placed from the model, each part follows its bone (or gets automatic weights if the mesh is one piece), a `pose-test` view shows the model bent, and the `.glb` gets "respiration" and "marche" animations.
6. **Fidelity loop and checks**: the agent compares the sheet with the reference and fixes the scene; the forge checks budget, dimensions, degenerate faces and open edges.

Three modes:
- **CAD** (`forge cao`): a part with exact dimensions, exported as STEP and STL, locally;
- **prototype** (`forge construit`): everything is built locally, no external service;
- **near-final** (`forge meshy`): the paid [Meshy](https://www.meshy.ai) API turns an image into a textured model; the forge imports it, scales it, renders it next to the reference and checks it, then the agent retouches it in the scene.

### Install

```bash
git clone https://github.com/protocolsafe/blender-forge-prototypages-game ~/.claude/skills/blender-forge-prototypages-game
```

You need Rust (`cargo`) to build `forge` on first use, and Blender 4.2 or later, on the PATH or set in `FORGE_BLENDER`. Blender runs with `--factory-startup --offline-mode`: no user add-ons, no network. Only the `meshy` command uses the network (api.meshy.ai), and only when you run it.

### The Meshy key

`forge meshy` reads the key from the `MESHY_API_KEY` environment variable, nowhere else:

1. Pro plan or higher on meshy.ai (the API is not available on the free plan);
2. create the key at https://www.meshy.ai/settings/api;
3. `export MESHY_API_KEY='msy_…'` in the terminal that starts Claude Code, or that line in `~/.bashrc` (a personal file, outside any repository).

Never in a repository file or in a conversation. Without a key, the command refuses and explains where to create one.

### The tool alone

```bash
cargo run -q --release -- verifie exemple-scene.json
cargo run -q --release -- construit exemple-scene.json --sortie lanterne --formats glb,stl
cargo run -q --release -- construit gobelin.json --sortie gobelin --moteur cycles --echantillons 128
cargo run -q --release -- meshy character.png --sortie hero --hauteur 1.7 --budget 20000
cargo run -q --release -- script   # the embedded Blender program, for review
```

Exit codes: 0 compliant, 1 defect found, 2 scene rejected or Blender failure. The only Python code is the program `forge` embeds (`src/blender.py.txt`) and hands to `blender -b` with the already checked scene: Blender can only be driven in Python.

### Limits

Manufactured objects, furniture, architecture and game props come out well. A face, a realistic animal or draped cloth stay an approximation, which the agent says before starting. The skeleton is a prototype skeleton: rigid parts or simple automatic weights, two templates (humanoid, quadruped), no controllers or IK. CAD mode is not a full parametric CAD package: no native fillets or chamfers (draw them in the sketch), no assemblies or drawings, and two faces of an operation must never coincide (the tool sticks out by at least 0.1 mm).

### Safeguards

- No third-party character, logo or protected design is copied, and no recognisable real person is modelled.
- No paid service without the user's consent. The Meshy key is never shown, written, or sent anywhere but the API.
- The agent publishes and sells nothing: it delivers the files.
