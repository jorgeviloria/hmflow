# Tipografías de la interfaz

Tres familias sin serifa, todas bajo **SIL Open Font License 1.1**, en tres pesos estáticos (400, 500 y 600). Se usan los TTF completos de la publicación oficial, no los recortes para web (les faltan las griegas).

| Familia | Origen | Versión (fecha) | Archivos | Licencia |
|---|---|---|---|---|
| IBM Plex Sans (de fábrica) | `github.com/IBM/plex`, publicación `@ibm/plex-sans`, `ibm-plex-sans.zip` → `fonts/complete/ttf/` | 1.1.0 (2024-11-13) | `IBMPlexSans-Regular`, `-Medium`, `-SemiBold` | `LICENSE.txt` del zip |
| Inter | `github.com/rsms/inter`, `Inter-4.1.zip` → `extras/ttf/` | 4.1 (2024-11-16) | `Inter-Regular`, `-Medium`, `-SemiBold` | `LICENSE.txt` del zip |
| Source Sans 3 | `github.com/adobe-fonts/source-sans`, `TTF-source-sans-3.052R.zip` → `TTF/` | 3.052R (2023-04-04) | `SourceSans3-Regular`, `-Medium`, `-Semibold` | `LICENSE.md` de la etiqueta `3.052R` (el zip TTF no la trae) |

## Por qué se mide

egui 0.37 da forma al texto con `harfrust::ShapeOptions::new()` (`epaint-0.37.0/src/text/text_layout.rs:1605`), sin funciones OpenType, y ni `FontTweak` ni `TextFormat` permiten activarlas. **No puede activar `tnum`**: las cifras de ancho único tienen que venir ya así en el archivo.

## Resultado de `revisar.py`

```bash
python3 revisar.py <carpeta con los TTF>/*/*.ttf
```

Cada archivo se mide sobre los caracteres `αβγδεηλμνρστφψωΔ₀₁₂₃₄₅₆₇₈₉²³·°×−…«»`. Los nueve archivos originales:

| Archivo | Peso | `tnum` | Cifras 0–9 de ancho único | Avances de las cifras | Glifos que faltan |
|---|---|---|---|---|---|
| IBMPlexSans-Regular | 400 | no | **sí** | 600 | ninguno |
| IBMPlexSans-Medium | 500 | no | **sí** | 600 | ninguno |
| IBMPlexSans-SemiBold | 600 | no | **sí** | 600 | ninguno |
| Inter-Regular | 400 | sí | no | 833 a 1323 (9 valores) | ninguno |
| Inter-Medium | 500 | sí | no | 850 a 1344 (9 valores) | ninguno |
| Inter-SemiBold | 600 | sí | no | 866 a 1364 (9 valores) | ninguno |
| SourceSans3-Regular | 400 | no | **sí** | 497 | ninguno |
| SourceSans3-Medium | 500 | no | **sí** | 505 | ninguno |
| SourceSans3-Semibold | 600 | no | **sí** | 513 | ninguno |

## Decisión por fuente

- **IBM Plex Sans: A.** Las cifras ya comparten avance; el archivo se usa tal cual (sin modificar, así que no se toca el nombre reservado).
- **Source Sans 3: A.** Igual: se usa tal cual.
- **Inter: B (hecho).** Las cifras no comparten avance, pero la fuente tiene `tnum`: se fijó en el archivo con `opentype-feature-freezer` 1.32.2 (fontTools 4.68.0, en un venv) y sin renombrar la familia:

  ```bash
  python3 -m venv venv && venv/bin/pip install opentype-feature-freezer
  for w in Regular Medium SemiBold; do venv/bin/pyftfeatfreeze -f tnum Inter-$w.ttf salida/Inter-$w.ttf; done
  ```

  Después, `revisar.py` da cifras de ancho único y ningún glifo que falte:

  | Archivo | Peso | `tnum` | Cifras de ancho único | Avance | Glifos que faltan |
  |---|---|---|---|---|---|
  | Inter-Regular | 400 | sí | **sí** | 1328 | ninguno |
  | Inter-Medium | 500 | sí | **sí** | 1327 | ninguno |
  | Inter-SemiBold | 600 | sí | **sí** | 1325 | ninguno |

  Son los archivos que están en el repositorio desde la Tarea 2.
  - Nota de licencia: la licencia de Inter no declara «Reserved Font Name» (las de Plex —«Plex»— y Source Sans —«Source»— sí), así que modificar Inter no obliga a renombrarla.

## Tamaño en el binario

| Familia | Archivo | Bytes |
|---|---|---|
| IBM Plex Sans | Regular / Medium / SemiBold | 200 500 / 202 460 / 202 632 |
| Inter (con `tnum`) | Regular / Medium / SemiBold | 411 736 / 417 396 / 419 840 |
| Source Sans 3 | Regular / Medium / Semibold | 431 196 / 424 748 / 425 904 |

Los nueve suman 3 136 412 bytes. `ls -l target/release/hmflow-egui`, compilación release: **18 848 304 → 22 032 208 bytes** (+3 183 904, unos 3,0 MiB).
