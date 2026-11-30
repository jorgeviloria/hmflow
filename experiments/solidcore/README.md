# Prototipo de rodetes con SolidCore

El ejecutable construye un STEP AP242 desde las rejillas que HMFlow entrega a OCCT. SolidCore interpola las caras de presión y succión, crea las tapas regladas, cose el álabe, revoluciona la envolvente y el canal, corta las copias rotadas y mecaniza el diámetro exterior. OCCT abre los dos STEP y aplica las mismas sondas de caras, espesor y garganta. La comparación mide el desplazamiento de ambas caras y la variación de espesor con sondas de presión a succión. Los cortes de descarga permiten medir la garganta y comprobar el número y la periodicidad de los pasos libres.

## Reproducción

Desde la raíz del repositorio, con OpenCascade disponible y con acceso al repositorio de SolidCore para la primera compilación:

```sh
HMFLOW_SOLIDCORE_FIXTURES="$PWD/target/solidcore-prototype/fixtures" \
  cargo test --manifest-path crates/hmflow/Cargo.toml export -- --nocapture

cargo run --locked --manifest-path experiments/solidcore/Cargo.toml \
  --target-dir target/solidcore-prototype/build -- \
  target/solidcore-prototype/fixtures target/solidcore-prototype/results
```

El primer comando guarda las rejillas de construcción, las sondas y el STEP de referencia de cada caso. El segundo acepta un directorio de muestras o un archivo `*-input.json`. Escribe un STEP y un informe JSON por rodete. El JSON incluye las tres secciones y el volumen integrado por OCCT con tolerancia relativa solicitada de 10⁻⁸. El ejecutable devuelve un estado de error si algún caso falla.

## Resultados radiales

Máximos de las tres secciones medidos en mm. Cada par muestra OCCT → SolidCore, comparado con la malla común. La diferencia de garganta entre motores se calcula en cada sección antes de tomar el máximo.

| Rodete | Error de presión | Error de succión | Error de espesor | Error de garganta | Diferencia de garganta entre motores |
| --- | ---: | ---: | ---: | ---: | ---: |
| Radial 120/45 | 0,09256 → 0,09338 | 0,08868 → 0,08999 | 0,00674 → 0,00757 | 0,05151 → 0,05024 | 0,00131 |
| Radial de gran caudal | 0,16677 → 0,16798 | 0,15961 → 0,16223 | 0,01048 → 0,01186 | 0,14833 → 0,14739 | 0,00095 |
| 4HH con contorno editado | 0,28797 → 0,29219 | 0,27540 → 0,27949 | 0,01560 → 0,01576 | 0,02371 → 0,02324 | 0,00051 |

Los tres STEP de SolidCore reabrieron en OCCT como sólidos únicos válidos. Mantuvieron los diámetros exteriores y los agujeros del eje, los **7, 7 y 6 pasos libres** y su periodicidad en los tres cortes. Las diferencias de volumen SolidCore − OCCT fueron **−0,91**, **+1,90** y **+18,90 mm³**, respectivamente, todas inferiores al **0,001 %** en valor absoluto. El volumen se compara con la misma integración adaptativa en ambos archivos para que el tipo de superficie STEP no sesgue la cuadratura.

Un visor STEP externo abrió los tres STEP generados por SolidCore, incluido el radial de gran caudal cuyo STEP de OCCT había rechazado. El resultado cubre estos tres radiales y la revisión de SolidCore fijada en el manifiesto. La fidelidad entre estaciones sigue limitada por la interpolación de las caras. La aceptación para fabricación depende de las tolerancias del plano.

## Rodete semiaxial

El caso usa 360 m³/h, 15 m, 2900 rpm y siete álabes. Ambos motores reciben los mismos perfiles meridionales y 81 estaciones de cuerda tomadas de la malla de metal de 241 estaciones. La auditoría conserva esa malla completa y usa un radio distinto por sección, 0,05 mm hacia dentro del límite común de la malla y el labio exterior. Las sondas de las caras se toman antes de ese labio. El útil del canal se prolonga 0,9 mm en radio para que la envolvente defina la descarga oblicua.

```sh
HMFLOW_SOLIDCORE_FIXTURES="$PWD/target/solidcore-prototype/semiaxial-fixtures" \
  cargo test --manifest-path crates/hmflow/Cargo.toml export_semiaxial_for_solidcore -- --ignored --nocapture

cargo run --locked --manifest-path experiments/solidcore/Cargo.toml \
  --target-dir target/solidcore-prototype/build -- \
  target/solidcore-prototype/semiaxial-fixtures target/solidcore-prototype/semiaxial-results
```

SolidCore requirió cerrar una unión con aristas exactamente coincidentes y separar el perfil exterior del cubo en su máximo radial para revolucionarlo. OCCT rehace solo las dos filas de prolongación antes de interpolar: la raíz, cuando cruza el eje, queda sobre el rayo del cubo a 1 mm, y la punta queda 2 mm por fuera del contorno, a la misma cota. SolidCore interpola la rejilla tal como llega. Las sondas siguen tomadas del metal común. Los máximos de las tres secciones están en mm y cada par es OCCT → SolidCore. La diferencia de garganta entre motores se toma en cada sección antes del máximo.

| Rodete | Error de presión | Error de succión | Error de espesor | Error de garganta | Diferencia de garganta entre motores |
| --- | ---: | ---: | ---: | ---: | ---: |
| Semiaxial 360/15 | 0,03979 → 0,03517 | 0,04203 → 0,04396 | 0,01011 → 0,01101 | 0,01187 → 0,00823 | 0,00710 |

Los dos STEP reabrieron en OCCT como sólidos únicos. Mantuvieron el diámetro exterior de 163,195 mm, el agujero de 25 mm, los **7 pasos libres** y la periodicidad en los tres cortes. La diferencia de volumen SolidCore − OCCT fue **−78,33 mm³**, un 0,027 % del volumen de OCCT. El volumen usa la misma integración adaptativa, con tolerancia relativa de 10⁻⁸, en los dos archivos.
