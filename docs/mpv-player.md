# Moteur de lecture MPV (branche de test)

Cette branche remplace, pour les tests, le couple **WebKitGTK + hls.js +
proxy ffmpeg** par **mpv** comme moteur de lecture natif.

## 1. Pourquoi mpv

WebKitGTK n'expose aux MSE qu'un sous-ensemble de codecs :

- H.264 / AAC : OK
- HEVC 1080p50 : instable (flicker)
- MPEG-2, MPEG-4 Part 2, VC-1 : absents
- AC-3 / E-AC-3 / AC-4 / MP2 / DTS : remux ou transcodage nécessaires

Le proxy `ffmpeg` actuel corrige le problème mais coûte cher : sonde
`ffprobe` de 1 à 3 s, transcodage CPU, buffering sur les chaînes 4K.

mpv décode nativement **tous** ces codecs via FFmpeg, avec accélération
matérielle (`--hwdec=auto-safe`), sans sonde préalable et sans transcodage.
C'est le moteur utilisé par Jellyfin, Stremio, IINA, etc.

## 2. Architecture

```
Svelte (contrôles)  ──invoke──▶  Rust (src-tauri/src/mpv.rs)
        ▲                              │
        │        Tauri event           │ JSON IPC (socket Unix)
        └────── "mpv-event" ◀──────────┤
                                       ▼
                                  processus mpv
                                  (fenêtre vidéo)
```

- `mpv_start` lance mpv avec `--input-ipc-server`, `--keep-open=yes`,
  `--hwdec=auto-safe`, l'User-Agent navigateur et le `Referer` déduit de
  l'URL.
- Un thread Rust lit les messages IPC et les réémet vers le frontend via
  l'événement `mpv-event` (les `time-pos` sont limités à 4/s).
- Les commandes (`cycle pause`, `seek`, `set_property volume`, `quit`, …)
  passent par `mpv_command` / `mpv_set_property`.
- À la fermeture de l'app, le processus mpv est arrêté (`RunEvent::Exit`).

Le lecteur WebKit historique reste disponible : un sélecteur **MPV /
WebKit** dans l'en-tête du lecteur permet de comparer les deux moteurs sur
la même chaîne.

### Pourquoi le processus mpv plutôt que libmpv lié ?

Le rendu de `libmpv` dans une fenêtre Tauri/WebKitGTK exige une surface
OpenGL dédiée et `libmpv-dev` au moment du build. Pour une branche de test,
piloter le binaire `mpv` par IPC JSON utilise **exactement les mêmes
décodeurs FFmpeg** (donc les mêmes capacités codec) sans dépendance de
compilation supplémentaire. L'intégration est isolée derrière les commandes
Tauri (`mpv_start`, `mpv_command`, …) : un passage ultérieur à `libmpv`
avec rendu embarqué ne toucherait que `src-tauri/src/mpv.rs`.

## 3. Installation de mpv

Deux options :

```bash
# Option A — paquet système (recommandé)
sudo apt install mpv

# Option B — copie locale sans root (outil de test)
./scripts/setup-mpv.sh
```

`scripts/setup-mpv.sh` télécharge mpv et ses dépendances manquantes avec
`apt-get download`, puis les extrait dans `tools/mpv/`. Le backend résout
automatiquement `tools/mpv/usr/bin/mpv` (aucune variable à définir).

Ordre de résolution du binaire :

1. `IPTV_MPV_BIN=/chemin/vers/mpv`
2. `tools/mpv/usr/bin/mpv` (relatif au dépôt ou aux ancêtres de l'exécutable)
3. `/usr/bin/mpv`, `/usr/local/bin/mpv`
4. `mpv` dans `PATH`

## 4. Utilisation

1. Lancer l'application (build release ou `cargo tauri dev`).
2. Ouvrir une chaîne : le moteur MPV est sélectionné par défaut s'il est
   disponible.
3. Le lecteur affiche l'état, le codec et les contrôles ; **la vidéo est
   rendue dans la fenêtre mpv**.
4. Utiliser le sélecteur **MPV / WebKit** pour basculer à chaud.

Contrôles disponibles dans l'app : lecture/pause, redémarrage, position,
volume, mute, plein écran. La fenêtre mpv conserve aussi son OSC natif.

Le choix du moteur est mémorisé dans `localStorage` (`playerEngine`).

## 5. Vérifications

```bash
# Backend
cd src-tauri
cargo test mpv:: -- --include-ignored

# Frontend
export PATH="$HOME/.nvm/versions/node/v22.23.5/bin:$PATH"
npm run build
```

Le test `ipc_round_trip` lance un mpv headless (`--vo=null`) et vérifie
l'aller-retour IPC. Il est ignoré par défaut.

### Checklist de test recommandée

Comparer **MPV** et **WebKit** sur les cas qui posaient problème :

| Chaîne / cas | Codec attendu | À vérifier avec MPV |
|--------------|---------------|---------------------|
| `\|TN\| AL WATANIA 2` (645) | MPEG-2 + MP2 | lecture directe, audio présent |
| Variante HD 4375 | H.264 + MP2 | pas de remux, audio OK |
| `beIN Sports 1 HEVC` | HEVC 1080p50 | pas de flicker, pas de transcode |
| `Canal+ FHD Dolby` | H.264 + E-AC-3 | audio Dolby décodé nativement |
| Chaîne 4K/UHD | HEVC Main10 + E-AC-3 | décodage matériel si dispo, pas de proxy |
| Film VOD `.mkv` | variable | ouverture directe, seek via mpv |

Sur chaque cas, surveiller :

```bash
# Processus mpv et consommation CPU
pgrep -af "iptv-mpv"
top -p "$(pgrep -f 'iptv-mpv' | head -1)"
```

## 6. Dépannage

| Symptôme | Cause / solution |
|----------|------------------|
| Bouton MPV grisé | mpv introuvable : `sudo apt install mpv` ou `scripts/setup-mpv.sh` |
| `mpv did not open its IPC socket` | binaire cassé / libs manquantes ; voir le log indiqué |
| Pas de fenêtre vidéo | session Wayland sans pilote ; tester `MPV` depuis un terminal pour voir stderr |
| Codec affiché mais écran noir | forcer `IPTV_MPV_HEADLESS=0` et vérifier `~/.config/mpv/mpv.conf` |

Journaux : `/tmp/iptv-mpv-<pid>-<génération>.log`.

Variables utiles :

- `IPTV_MPV_BIN` : chemin explicite vers mpv.
- `IPTV_MPV_HEADLESS=1` : `--vo=null --ao=null` (tests sans écran).

## 7. Limites connues de cette branche

- **Fenêtre séparée** : mpv rend la vidéo dans sa propre fenêtre ; le
  modal de l'app sert de télécommande. L'embarquement via `--wid` (X11)
  n'est pas implémenté ici.
- **Wayland** : mpv utilise Wayland nativement ; l'embedding X11 n'est pas
  concerné puisque la fenêtre est séparée.
- **Pas de reprise VOD** : le redémarrage repart de zéro (pas de
  mémorisation de position).
- **Pas de sélection de piste** audio/sous-titres dans l'UI (disponible via
  l'OSC mpv).
- Le proxy `ffmpeg` reste dans le code pour le moteur WebKit de comparaison.
