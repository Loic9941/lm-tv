# Phase 5 — Matrice de validation QA

Branche : `feature/netflix-ui` — date : 2026-12-06.
Prérequis vérifiés : phases 1 à 4 committées (`1f45296`, `6c93448`, `11d4cfe`, `afc1fd7`).

Cette matrice consolide les validations **automatisées** (rejouables, cf. §1-§3) et la
matrice **manuelle** restante à parcourir sous Tauri (`npm run tauri dev`, §4).

---

## 1. Vérifications automatisées

| Contrôle | Commande | Résultat |
| --- | --- | --- |
| Build de production | `npx ng build` | ✅ (seul l'avertissement préexistant de budget « initial bundle » subsiste) |
| Tests unitaires | `CHROME_BIN=<chrome-headless-shell> npx ng test --watch=false --browsers=ChromeHeadless` | ✅ **31/31 SUCCESS** (avant phase 5 : 25 échecs préexistants — providers manquants dans les specs) |
| Couleurs codées en dur interdites (`#343a40`, `#007bff`, `#0d6efd`, `#292b2c`, `#0b5ed7`) dans le CSS des composants | `grep -rn -iE '#343a40\|#007bff\|#0d6efd\|#0b5ed7\|#292b2c' src/app --include='*.css'` | ✅ aucun résultat |
| Styles morts supprimés | audit classes CSS vs templates | ✅ `.text-small` (×3 modals), `.check-disabled` (source-tile), `.loading-center` (loading) retirés ; les classes « orphelines » restantes (`modal-content`, `toast-container`, `mat-mdc-menu-*`, `help-modal__container`) sont générées à l'exécution (ng-bootstrap / toastr / Material / ng-keyboard-shortcuts) et conservées |
| Polices auto-hébergées | `src/assets/fonts` + `@font-face` dans `src/styles.css` | ✅ aucun `fonts.googleapis.com` |
| `src-tauri/**` | hors périmètre phase 5 | ✅ intouché |

## 2. Balayage responsive (headless Chrome, 6 largeurs imposées)

Méthode : `ng serve` + `chrome-headless-shell` piloté par Puppeteer avec un stub de
l'IPC Tauri (`window.__TAURI_INTERNALS__`) et des chaînes factices ; captures et mesures
dans `/tmp` (script hors dépôt).

| Largeur | Colonnes grille (Favorites) | Débordement horizontal `body` | Onglets `viewMode-0..4` | `#search` | `#first` / `tile-N` | Topbar |
| --- | --- | --- | --- | --- | --- | --- |
| 1920 | 6 | aucun | 5 | oui | oui | une ligne |
| 1400 | 6 | aucun | 5 | oui | oui | une ligne |
| 1200 | 5 | aucun | 5 | oui | oui | une ligne |
| 992 | 4 | aucun | 5 | oui | oui | une ligne |
| 768 | 3 | aucun | 5 | oui | oui | une ligne |
| 576 | 2 | aucun | 5 | oui | oui | repli : actions passent sous la ligne des onglets, onglets visibles et cliquables |

Compléments vérifiés à chaque largeur :

- Mode browse (Accueil) : hero présent + 2 rangées (`Continue Watching`, `My Favorites`) ✅
- Rangées horizontales ~45vw en mobile (2,5 tuiles visibles à 576px) ✅
- IDs de focus intacts dans le DOM (`viewMode-0..4`, `search`, `first`, `tile-*`) ✅
- `F1` ouvre l'overlay d'aide raccourcis (Ctrl+F, Ctrl+A/S/D/R, Ctrl+Q/W/E, flèches),
  `Escape` le referme ✅
- Anneau de focus visible sur les onglets (navigation clavier / télécommande) ✅

## 3. Raccourcis et IDs — rappel du contrat

- Raccourcis : Ctrl+F / Ctrl+Space (recherche), Ctrl+A/S/D/R (modes), Ctrl+Q/W/E
  (filtres média), flèches (navigation tuiles), Tab, Escape, menu contextuel, tooltips.
- IDs : `viewMode-0..4`, `filter-0..2`, `tile-{i}`, `first`, `search` — aucun renommé
  ni supprimé pendant la phase 5 (les specs et le balayage ci-dessus le vérifient).

## 4. Matrice manuelle (à parcourir sous `npm run tauri dev`)

Légende : ✅ = validé automatiquement (CI/headless) ; ⬜ = contrôle manuel restant.

| Vue / élément | Cohérence tokens | Responsive | Clavier / focus | Interactions & modals |
| --- | --- | --- | --- | --- |
| Accueil — mode browse (hero + rangées) | ✅ captures | ✅ §2 | ✅ F1, flèches (headless) | ⬜ clic tuile → lecture, scroll rangées à la souris |
| Grille All / Categories / History / Favorites / Hidden | ✅ captures | ✅ §2 | ✅ IDs vérifiés | ⬜ tri, menu contextuel, tooltips |
| Recherche (pill repliée → dépliée) | ✅ capture | ✅ §2 | ✅ Ctrl+F | ⬜ saisie, Escape, recherche par mots-clés |
| Settings | ⬜ | ⬜ | ⬜ Tab/Entrée | ⬜ édition source, badges time-ago |
| Setup | ⬜ | ⬜ | ⬜ | ⬜ ajout source, validateurs (`empty`, `source-name-exists`) |
| Modals edit-channel / edit-group / delete-group / confirm-delete / import / restream | ⬜ | ⬜ | ⬜ Escape ferme | ⬜ soumission, typeahead, toasts |
| Modals epg / epg-item | ⬜ | ⬜ | ⬜ | ⬜ navigation dates, ajout/retirer EPG |
| Modals error / confirm (setup) / whats-new | ⬜ | ⬜ | ⬜ | ⬜ ouverture/fermeture |
| Download manager | ✅ capture indirecte | ⬜ |  | ⬜ progression, annulation |
| Loading (test-pattern SMPTE) | ⬜ |  |  | ⬜ affichage au démarrage |
| Scroll-to-top | ✅ | ⬜ | ⬜ | ⬜ apparition > 300px |

## 5. Captures (`screenshots/`)

Anciens `demo1*`/`demo2*` (UI pré-redesign) remplacés :

- `demo1.png` / `demo1_linux.png` — Accueil en mode browse (hero + rangées),
  1920×1080 @1,5x puis 1134×930.
- `demo2.png` / `demo2_linux.png` — grille Favorites (tuiles 16:9, chips de filtres),
  mêmes dimensions.

Méthode : `ng serve` + `chrome-headless-shell` (Puppeteer) + stub IPC Tauri avec
chaînes factices (wordmarks SVG transparents, conformes au design `object-fit: contain`
des tuiles/hero). Script de capture conservé hors dépôt (`/tmp/opencode/shoot/`).

## 6. Bug trouvé et corrigé pendant la QA

- **Placeholder de recherche visible à l'état replié** : la pill 40px affichait
  « Type t… » par-dessus la loupe (texte du placeholder non masqué). Corrigé dans
  `src/app/home/home.component.css` : `#search::placeholder { color: transparent }`,
  réaffiché au `:focus`. Découvert via les captures headless.

## 7. Hors périmètre / reste manuel

- Validation sous Tauri réel (IPC natif, zoom webview, tray, fenêtre multi-écrans) :
  à faire sous `npm run tauri dev` (section 4).
- `src-tauri/**` : strictement hors périmètre phase 5.