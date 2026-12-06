# blender-forge

Une skill [Claude Code](https://claude.com/claude-code) pour créer des **modèles 3D dans Blender** à partir d'une description ou d'une image de référence. L'agent décrit l'objet en volumes, matériaux et modificateurs ; l'outil Rust `forge` vérifie la scène, construit le modèle avec Blender sans fenêtre, l'exporte, le rend sous plusieurs angles et contrôle le résultat.

Par [Protocol Safe](https://www.protocol-safe.fr). Licence MIT.

## Ce qu'elle fait

1. **Brief** : usage (jeu, rendu, impression 3D), style, cotes réelles et budget de triangles.
2. **Lecture de la référence**, si une image est fournie : silhouette, proportions, matières, puis découpage de l'objet en volumes.
3. **Scène** dans un `scene.json` : 15 formes (dont sections, import de .glb, profil extrudé, révolution, tube et métaboules), 14 modificateurs (sculpte, biseau, booléen, réseau, miroir, déformation, déplacement…) et des matériaux PBR. Elle est vérifiée par `forge verifie`.
4. **Construction** avec `forge construit` :
   - un `.blend` modifiable et des exports `.glb`, `.fbx`, `.obj` ou `.stl` ;
   - des rendus EEVEE, Cycles ou aperçu sous plusieurs angles ;
   - une planche qui place la référence à côté des vues ;
   - un rapport mesuré.
5. **Boucle de fidélité** : l'agent compare la planche à la référence et corrige la scène jusqu'à ce que le résultat soit fidèle.
6. **Contrôle** : budget de triangles, cotes attendues, objets vides, faces dégénérées et arêtes ouvertes (pour l'impression).

Deux modes :
- **prototype** (`forge construit`) : tout est construit en local à partir de la scène, sans service extérieur ;
- **quasi final** (`forge meshy`) : pour un personnage ou une créature, l'API [Meshy](https://www.meshy.ai) (payante, clé dans `MESHY_API_KEY`) tire de l'image un modèle texturé ; la forge l'importe (forme `importe`), le met à l'échelle, le rend à côté de la référence et le contrôle, puis l'agent le retouche dans la scène.

## Installer

```bash
git clone https://github.com/protocolsafe/blender-forge ~/.claude/skills/blender-forge
```

Il faut Rust (`cargo`) pour compiler `forge` au premier appel, et Blender 4.2 ou plus, dans le PATH ou indiqué par `FORGE_BLENDER`. Blender se lance avec `--factory-startup --offline-mode` : aucun module complémentaire de l'utilisateur, aucun accès réseau. Seule la commande `meshy` appelle le réseau (api.meshy.ai), et seulement quand on la lance.

## L'outil seul

```bash
cargo run -q --release -- verifie exemple-scene.json
cargo run -q --release -- construit exemple-scene.json --sortie lanterne --formats glb,stl
cargo run -q --release -- construit exemple-scene.json --sortie lanterne --moteur cycles --echantillons 128
MESHY_API_KEY=… cargo run -q --release -- meshy personnage.png --sortie heros --hauteur 1.7 --budget 20000
cargo run -q --release -- script   # le programme Blender embarqué, pour relecture
```

Codes de sortie : 0 conforme, 1 défaut trouvé, 2 scène refusée ou échec de Blender.

Blender ne se pilote qu'en Python. Le seul code Python est donc le programme que `forge` embarque (`src/blender.py.txt`) et donne à `blender -b` avec la scène déjà vérifiée. Il ne s'exécute qu'avec cette scène.

## Limites

Les objets manufacturés, le mobilier, l'architecture et les accessoires de jeu sont bien reproduits. Un visage, un animal réaliste ou un tissu drapé n'en restent qu'une approximation, que l'agent annonce avant de commencer.

## Garde-fous

- Aucun personnage, logo ni design protégé de tiers n'est copié, et aucune personne réelle reconnaissable n'est modélisée.
- Pas de service payant sans l'accord de l'utilisateur. La clé Meshy n'est jamais affichée, écrite ni envoyée ailleurs qu'à l'API : le téléchargement du modèle (lien signé) part sans elle.
- L'agent ne publie ni ne vend rien : il livre les fichiers.
