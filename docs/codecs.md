# Codecs, détection et transcodage

Ce document décrit les codecs réellement utilisés par le fournisseur, ce que
WebKitGTK sait décoder, et les règles appliquées par l'application pour choisir
entre lecture directe, remux audio et transcodage vidéo.

## 1. Méthode d'échantillonnage

- Liste complète : 5 769 chaînes live (`/tmp/opencode/live_streams.json`).
- Échantillon ciblé : 35 chaînes tunisiennes (`|TN|`), 10 SD, 8 4K/UHD, 6 HEVC.
- Échantillon aléatoire : 40 chaînes supplémentaires.
- Sonde : `ffprobe` avec un User-Agent navigateur, sur l'URL HLS du fournisseur
  (`/live/<user>/<pass>/<id>.m3u8`), redirigée vers le CDN.

## 2. Résultats observés

| Catégorie | Vidéo | Résolution | Audio | Exemples |
|-----------|-------|------------|-------|----------|
| SD / HD / FHD (majorité) | H.264 High/Main | 720×576, 1280×720, 1920×1080 | AAC-LC, parfois **MP2** | TF1 HD, France 2 FHD, TN TV |
| SD ancienne | **MPEG-2 video** | 720×576, 4:3 | **MP2** | `|TN| AL WATANIA 2` (645), `|TN| HANNIBAL` (410) |
| HEVC | HEVC Main | 1920×1080, 50 fps | AAC, parfois E-AC-3 | beIN Sports 1 HEVC |
| 4K / UHD | **HEVC Main 10** | 3840×2160, 50 fps | **E-AC-3 5.1** ou AAC | TF1 4K, Canal+ 4K, France 2 4K |
| « Dolby » | H.264 | 1920×1080 | **E-AC-3** (parfois AC-3) | Canal+ FHD Dolby |

Points importants :

- Le suffixe `4K`, `UHD`, `HDR` ou `DOLBY` du nom **n'est pas fiable** : un
  canal « 4K HDR » peut être tagué `bt709` (SDR) par ffprobe.
- Plusieurs chaînes H.264 ont de l'audio **MP2**, que hls.js/MSE ne remuxe pas
  correctement : elles jouaient la vidéo sans son avant ce correctif.
- Le canal signalé `|TN| AL WATANIA 2` (645) est bien `mpeg2video` + `mp2`.
  Sa variante HD (4375) est H.264 + MP2 : elle nécessite un remux audio, pas
  un transcodage vidéo.

## 3. Support réel de WebKitGTK / GStreamer

WebKitGTK 2.52.6 + GStreamer 1.24.2, avec `gstreamer1.0-libav`.

| Élément | Support MSE | Remarque |
|---------|-------------|----------|
| H.264 / AVC | ✅ | chemin sûr |
| HEVC / H.265 | ⚠️ | mappé, mais flicker constaté sur 1080p50 |
| MPEG-2 video | ❌ | absent de `GStreamerRegistryScanner` MSE |
| MPEG-4 Part 2, VC-1 | ❌ | absents de la liste MSE |
| VP8 / VP9 / AV1 | ✅ | rare chez ce fournisseur |
| AAC, MP3, Opus, Vorbis, FLAC | ✅ | audio sûr |
| AC-3 / E-AC-3 / AC-4 | ⚠️ | décodeurs présents, remux hls.js peu fiable |
| MP2, DTS | ❌/⚠️ | à convertir en AAC |

## 4. Règles de décision

Appliquées dans `decidePlayback()` (`src/App.svelte`), après un `ffprobe`
unique (`probe_stream_info`).

| Vidéo | Audio | Décision | Coût |
|-------|-------|----------|------|
| H.264 | AAC / AC-3 / E-AC-3 | `passthrough` : segments TS relayés tels quels (voir §10) | nul |
| H.264 | MP3 / Opus / Vorbis / FLAC | `native` (HLS direct) | nul |
| H.264 | DTS, MP2, AC-4 | `remux` : copie vidéo + AAC | faible |
| HEVC ≤ 1080p | quelconque | `transcode` H.264/AAC, max 720p | moyen |
| HEVC > 1080p (4K) | quelconque | `transcode` H.264/AAC, max 720p + avertissement | élevé |
| MPEG-2, MPEG-4, VC-1, autre | quelconque | `transcode` H.264/AAC, max 720p | faible à moyen |
| Pas de vidéo | quelconque | `native` | nul |
| Sonde indisponible | — | `native`, puis fallback sur erreur | nul |

Règles complémentaires :

- **Pas d'upscale** : filtre `scale=-2:'min(720,ih)'`. Une chaîne SD reste en
  576p, une HD en 720p, une 4K descend en 720p.
- **HDR** : si `color_transfer` vaut `smpte2084` (PQ) ou `arib-std-b67` (HLG),
  une chaîne de tonemapping `zscale` + `tonemap=hable` est insérée avant le
  redimensionnement. Les canaux SDR gardent le chemin rapide.
- **Fallback** : si la lecture native échoue (`error` vidéo ou
  `fragParsingError` hls.js), l'application bascule une fois sur le proxy local.
- **Watchdog** : pour un flux proxifié, si rien ne joue après 12 s, un redémarrage
  est tenté, puis un message invite à essayer une autre variante.

## 5. Performances de transcodage mesurées

Machine : Intel Core i7-1165G7 (8 threads), Iris Xe, Ubuntu, ffmpeg 6.1.1.

| Source | Cible | Vitesse |
|--------|-------|---------|
| MPEG-2 SD 720×576 | H.264 576p25 | ~2,2× temps réel |
| HEVC 1080p50 | H.264 720p25 | ~2,3× temps réel |
| HEVC 4K 2160p50 | H.264 720p25 | ~0,09× en live (CDN limité), ~2× en local |

Conséquences :

- SD et 1080p HEVC sont confortablement transcodables en direct.
- Le 4K dépend surtout du débit du CDN : certains canaux 4K ne descendent
  qu'à ~190 Ko/s pour des segments de ~20 Mo, donc le buffering est inévitable,
  même sans transcodage. L'application affiche un avertissement explicite.
- VAAPI (`h264_vaapi`) n'est **pas** utilisé : le pilote Intel de cette machine
  n'expose que le mode CQP et le pipeline fragmenté MP4 échoue par moments
  (`Cannot allocate memory`). Le CPU libx264 est plus fiable ici.

## 6. Journalisation

Au lancement d'une chaîne, le terminal affiche :

```
[codec] /live/.../645.m3u8 video=mpeg2video profile=Main 720x576 yuv420p fps=25/1 hdr=-/- audio=mp2 ch=2 rate=48000
[codec] proxy requested: mpeg2video 720x576 is not supported by WebKitGTK; converting to H.264
[transcode] mode=video max_height=720 hdr_tonemap=false url=/live/.../645.m3u8
```

La console WebView reçoit en plus :

```
[codec] <titre>: h264/eac3 1920x1080 25/1 -> remux (H.264 video is fine but eac3 audio needs AAC conversion)
```

## 7. Vérifications manuelles

```bash
# Sonde brute
ffprobe -v error -user_agent "Mozilla/5.0 ... Chrome/120" \
  -show_streams -show_format -of json \
  "http://<serveur>/live/<user>/<pass>/645.m3u8"

# Transcodage SD MPEG-2 vers MP4 fragmenté
ffmpeg -v error -user_agent "Mozilla/5.0 ... Chrome/120" -i "<url>" -t 10 \
  -vf "scale=-2:'min(720,ih)',fps=25" \
  -c:v libx264 -preset ultrafast -tune zerolatency -profile:v main -pix_fmt yuv420p \
  -c:a aac -b:a 128k -ac 2 \
  -movflags frag_keyframe+empty_moov+default_base_moof -f mp4 /tmp/out.mp4
```

## 8. Limites connues

- Le probe ajoute quelques secondes avant le démarrage (lecture d'un segment).
  En cas d'échec, la lecture native est tentée sans blocage.
- Un flux 4K dont le CDN est lent ne peut pas être rendu fluide par
  transcodage ; préférer la variante HD de la chaîne.
- Le tonemapping HDR a été validé sur une source PQ synthétique, mais aucun
  canal réellement HDR n'a été observé chez ce fournisseur.

## 9. Cas testé : `|FR| CANAL+ LIVE 2 FHD` (stream 32493)

Sonde du 28/11/2026 : H.264 High, 1920×1080, 50 fps, `bt709`, audio **E-AC-3**
stéréo 48 kHz. Le nom `FHD` est ici cohérent avec le flux, contrairement aux
canaux `4K`/`DOLBY` mentionnés plus haut.

Test de lecture native (hls.js + WebKitGTK 4.1 / GStreamer) avec un segment
HLS téléchargé localement, donc sans influence du CDN :

- `MediaSource.isTypeSupported('video/mp4; codecs="avc1.640028, ec-3"')`
  renvoie `true`, mais **WebKit est trop permissif** : en lecture réelle,
  chaque segment provoque `fragParsingError` et aucune image n'est affichée.
- Le même segment remuxé en MP4 avec l'audio E-AC-3 conservée (`-c:a copy`)
  est lu par le `<video src>` en ~420 ms, audio et vidéo inclus. Le décodeur
  GStreamer `avdec_eac3` fonctionne donc ; c'est bien le chemin **MSE/hls.js**
  qui rejette l'audio `ec-3`, pas le codec lui-même.
- Conclusion : le chemin `native` ne peut pas lire ce canal. La politique
  `H.264 + E-AC-3 -> remux` est correcte et doit rester inchangée ; l'autoriser
  en natif serait une régression (écran noir + `fragParsingError`).

Sur le flux distant, le temps de démarrage mesuré est dominé par le réseau,
pas par la conversion :

| Étape | Durée mesurée |
|-------|---------------|
| `ffprobe` (probe initiale) | ~5,6 s |
| Premier octet du proxy de remux | ~10,8 s après son lancement |
| Téléchargement d'un segment `.ts` | 2,2 Mo en ~52 s (~43 Ko/s) |

Le flux est donc lent à ouvrir même sans transcodage vidéo : hls.js attend un
segment complet (2 à 5 Mo) avant de nourrir le MSE. Pour éviter de payer la
probe à chaque ouverture, le résultat est désormais mis en cache en mémoire
pendant la session (TTL 10 min) dans `src/App.svelte`. Un message
`Checking stream codec…` est affiché pendant la première sonde.

## 10. Lecture MPEG-TS brute (chemin rapide)

Un autre lecteur (type mpv/VLC/GStreamer) ouvre le même canal beaucoup plus
vite : il lit le flux TS **octet par octet**, sans attendre la fin d'un segment
HLS. Deux vérifications ont confirmé la piste :

- `gst-launch`/`playbin` sur l'URL HLS fournit les premiers buffers vidéo et
  audio (E-AC-3 inclus) en **~6,2 s** contre ~16-17 s pour le chemin
  `probe + proxy ffmpeg`.
- Un petit serveur local qui se contente de relayer les segments `.ts` du
  playlist HLS (sans ffmpeg) donne une première image WebKit en **~6,3 s**,
  avec `video.src = http://127.0.0.1:.../stream.ts` (Content-Type
  `video/mp2t`). WebKit refuse en revanche `video.src` pointant directement
  sur le `.m3u8` (`NotSupportedError`) : le relais TS est donc nécessaire.

L'application utilise maintenant ce chemin pour les chaînes H.264 dont l'audio
est AAC/AC-3/E-AC-3 : le backend (`get_ts_proxy_url`) lit la playlist et
transfère les segments `.ts` tels quels au `<video>`, en rejoignant le direct
(3 derniers segments) et en suivant les mises à jour de la playlist. MP2, DTS
et AC-4 restent sur le remux AAC ffmpeg, et HEVC/MPEG-2 restent en transcodage,
afin d'éviter toute régression. Si le relais TS échoue, l'ancien chemin
(hls.js ou proxy ffmpeg) reprend automatiquement.
