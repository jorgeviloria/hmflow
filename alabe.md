# Revisión técnica del generador de álabes

El problema geométrico más importante está en el borde de ataque de los álabes por fibras. El modelo meridional calcula el área usando el borde curvo, pero las fibras y la malla nacen sobre la recta entre sus extremos. En el caso probado, la curva se separa hasta **4,50 mm** de esa recta. La corrección más pequeña y urgente está en la vista 3D. El cálculo del espesor de respaldo entra en pánico si se le da un D₂ de **30 mm**.

La revisión sigue la línea media, el espesor, la malla, el paso hidráulico y el STEP. Incluye las rutas cilíndrica y mixta, una comprobación específica para rodetes especiales y las regresiones existentes del editor. Se revisó el árbol de trabajo actual y el único archivo editado para esta revisión fue este informe.

## 1. Evitar el pánico al calcular un espesor de respaldo · P1

**Evidencia.** La malla fija un radio de referencia mínimo de 8 mm y evalúa `clamp(1.0, r2 * 0.06)` antes de elegir la ruta del álabe. Con D₂ = 30 mm, los límites son 1 y 0,9 mm. La expresión ejecutada aisladamente en Rust entra en pánico. Esto puede ocurrir por debajo de D₂ ≈ 33,33 mm en la ruta con meridiano válido, incluso si los puntos ya traen su espesor. Queda por verificar qué entradas públicas alcanzan ese intervalo. [mesh.rs](/Users/operaciones/Proyectos/hmflow/crates/hmflow/src/mesh.rs:323)

**Plan.** Resolver el respaldo únicamente cuando falte un espesor. Definir si prevalece el mínimo absoluto o el máximo proporcional cuando son incompatibles. Si el diseño queda fuera del dominio admitido, devolver un error recuperable con el diámetro y los límites. Probar 30 y 34 mm y ambos lados del umbral, con espesor explícito y de respaldo. Comprobar también un diámetro inferior al mínimo de referencia, porque ese mínimo sigue dejando los límites invertidos.

## 2. Llevar el borde de ataque curvo a las fibras y la malla · P1

**Evidencia.** El editor genera una Bézier de cinco controles. El meridiano integra su área de revolución y la asigna a la primera estación. En cambio, `Fiber::point_in` obtiene media, cuarto y tres cuartos sobre la cuerda entre cubo y tapa. `fiber_cambers` toma esos puntos como nacimiento y `blades_from_fibers` vuelve a interpolar sobre la misma recta para construir cada fila de la malla. Así, una modificación del borde puede cambiar el área de ataque sin que la línea media del metal siga esa curva. [meridian.rs](/Users/operaciones/Proyectos/hmflow/crates/hm-design/src/meridian.rs:517) · [geometry.rs](/Users/operaciones/Proyectos/hmflow/crates/hm-design/src/geometry.rs:108) · [mesh.rs](/Users/operaciones/Proyectos/hmflow/crates/hmflow/src/mesh.rs:735)

**Reproducción.** Con 120 m³/h, 45 m y 2900 rpm, fijar `edge_shroud = 0.3`, `edge_hub = 0.5` y `p2_offset = -15 mm`. La sonda midió 4,50 mm entre la Bézier muestreada y su cuerda, la construcción que consume la ruta por fibras. La prueba meridional existente comprueba que cambia el área y que las estaciones posteriores son iguales. Falta una prueba que compare la curva editada con el ataque de una malla mixta. [Prueba meridional](/Users/operaciones/Proyectos/hmflow/crates/hm-design/tests/meridian.rs:1008)

**Plan.** Definir una correspondencia transversal única de cubo a tapa para la curva de ataque, las fibras y la malla. Transicionar hacia las secciones interiores con correspondencia continua, verificando que no se crucen ni se plieguen. Recalcular en cada fibra el radio de nacimiento, β₁, el desarrollo y el envolvimiento. Repartir el área de entrada por franjas con esa misma curva si el flujo por fibras debe representarla. Probar curva recta, curva pronunciada con extremos fijos, tres y cinco fibras y cubo sin fibra conforme. Aceptar cuando la línea media de ataque siga la curva de diseño dentro de la tolerancia de muestreo y la suma de áreas de las franjas recupere el área total.

## 3. Mantener la sección cilíndrica al cambiar el perfil de borde · P1

**Evidencia.** Con bordes romos, la ruta cilíndrica usa β para orientar el espesor en planta, con `dz = 0` y `dr = 1`. Al activar un perfil de borde, `shaped_blade` deriva la normal y el desarrollo de las variaciones axiales y radiales de cada fila. En una pared inclinada, aparece una componente axial en la normal incluso donde el perfil ya recuperó su espesor nominal. El flujo cilíndrico sigue desarrollando la sección con `[0, r, θ]`. Además, seleccionar el perfil aumenta el número de estaciones de la línea media cilíndrica a 200, lo que puede cambiar el resultado de la integración de θ. La comparación entre bordes debe controlar ambos efectos. [mesh.rs, ruta roma](/Users/operaciones/Proyectos/hmflow/crates/hmflow/src/mesh.rs:472) · [mesh.rs, ruta perfilada](/Users/operaciones/Proyectos/hmflow/crates/hmflow/src/mesh.rs:888) · [geometry.rs](/Users/operaciones/Proyectos/hmflow/crates/hm-design/src/geometry.rs:957) · [blade_flow.rs](/Users/operaciones/Proyectos/hmflow/crates/hm-design/src/blade_flow.rs:105)

**Plan.** Compartir la construcción de la sección cilíndrica y su dirección de espesor. Aplicar después el perfil local, el contacto con paredes y el mecanizado. Mantener el desarrollo meridional tridimensional para los álabes por fibras. Comparar caras de presión y succión en estaciones físicas comunes a media cuerda con paredes inclinadas y con paredes paralelas, primero con muestreo igual para aislar la normal. Después, repetir con el muestreo de producción y verificar convergencia. El cambio de forma debe concentrarse en el intervalo de transición configurado.

## 4. Distinguir el paso nominal del paso mecanizado · P1

**Evidencia.** La malla recorta la salida primero sobre la superficie meridional cuando se activa `meridional_cutoff`, y después aplica el límite cilíndrico D₂. El modelo de flujo obtiene sus paredes mediante `offsets_with_tip`. Con borde romo, esa función conserva los mismos desplazamientos al alternar el recorte. En una llamada directa a `blade_passage` con el mismo diseño cilíndrico y meridiano, cambiar solo ese indicador dejó idénticas las áreas, las coordenadas angulares, la velocidad absoluta y la presión total. El solucionador usa una aproximación geométrica válida para su dominio nominal, pero esa salida carece de información sobre el mecanizado. [outlet.rs](/Users/operaciones/Proyectos/hmflow/crates/hmflow/src/mesh/outlet.rs:13) · [blade_edges.rs](/Users/operaciones/Proyectos/hmflow/crates/hm-geometry/src/blade_edges.rs:194) · [blade_flow.rs](/Users/operaciones/Proyectos/hmflow/crates/hm-design/src/blade_flow.rs:86)

**Plan.** Definir qué resultado necesita el editor. Si se quiere una estimación del paso mecanizado, proyectar los límites de presión y succión ya recortados al plano conforme de la sección, con atención a que ambos lados pueden terminar en posiciones distintas. Si se mantiene el modelo nominal, identificarlo como tal y mostrar la garganta mecanizada con la medida geométrica existente. Probar dos casos de corte, uno que alcance ambas caras y otro que cambie principalmente una. Comparar la apertura contra la malla en ataque, media cuerda y salida. Separar la garganta geométrica entre álabes del área hidráulica aproximada.

## 5. Identificar qué sección representan las métricas de rodete mixto · P2

**Evidencia.** `geometry_impl` conserva el envolvimiento de la línea radial en `impeller.wrap_angle` aunque haya fibras. El informe presenta ese campo como envolvimiento general y lista por separado los de las fibras. Para 360 m³/h, 20 m, 1450 rpm y desviaciones de cubo de +9° en ambas manijas, la sonda obtuvo **63,144°** en la referencia radial, **79,609°** en cubo y **95,546°** en media y tapa. La diferencia del cubo respecto a media es coherente con una prueba que preserva la desviación local en automático. En otra ruta, la carga del álabe y ciertas pérdidas bajo carcasa usan la longitud radial, de modo que esa referencia también tiene consecuencias en la interpretación hidráulica. El código revisado permite identificar esa aproximación. Su efecto sobre las pérdidas requiere una comparación calibrada. [geometry.rs](/Users/operaciones/Proyectos/hmflow/crates/hm-design/src/geometry.rs:983) · [report.rs](/Users/operaciones/Proyectos/hmflow/crates/hm-design/src/report.rs:536) · [Cálculo de carga y pérdidas](/Users/operaciones/Proyectos/hmflow/crates/hm-design/src/lib.rs:4445)

**Plan.** Etiquetar el campo actual como referencia radial y mostrar el envolvimiento de la fibra media o el intervalo por fibras cuando el informe describe la geometría mixta. Si el reporte se consume de forma programática, añadir un campo explícito para la geometría efectiva y conservar la semántica del campo existente. Antes de sustituir la longitud en las correlaciones, documentar qué longitud exige cada una y calibrar la diferencia sobre diseños radiales y mixtos. Verificar que editar solo el cubo actualice su métrica y que el envolvimiento manual siga coincidiendo con θ de salida menos θ inicial.

## 6. Unificar la regla del espesor nominal · P2

**Evidencia.** La ruta cilíndrica roma convierte el espesor explícito de metros a milímetros y después aplica un mínimo de 0,4 mm en `faces_at`. La ruta con perfiles entrega el espesor recibido a `offsets_with_tip` sin ese mínimo. Con 0,3 mm nominales, en una sección interior anterior al mecanizado las dos rutas aplican 0,4 y 0,3 mm respectivamente. El cálculo de paso usa el nominal de diseño. También difiere la forma de interpretar el espesor de respaldo entre la ruta cilíndrica y la de fibras. [mesh.rs, espesor de respaldo](/Users/operaciones/Proyectos/hmflow/crates/hmflow/src/mesh.rs:880) · [mesh.rs, aplicación del espesor](/Users/operaciones/Proyectos/hmflow/crates/hmflow/src/mesh.rs:1105)

**Plan.** Resolver y validar el espesor nominal en el límite entre diseño y construcción de caras. Distinguir un espesor ausente de un valor explícito inválido. Aplicar el adelgazamiento de punta después de resolver el nominal, para conservar puntas que se cierran a espesor cero por diseño. Probar ausencia, cero con la semántica de respaldo vigente, un valor inválido y los alrededores de 0,4 mm. Comparar el espesor efectivo en una sección interior con el que se entrega al flujo y al CAD.

## 7. Validar caras y holgura de paso sobre el metal construido · P2

**Evidencia.** `blade_face` rechaza triángulos invertidos o degenerados comparando su orientación con la línea media. Las caras laterales cilíndricas romas pasan por `quad` y `tri`, que emite índices incluso cuando la normal se convierte en cero. La comprobación local de orientación tampoco detecta por sí sola el contacto con un álabe vecino. El solucionador hidráulico sí rechaza el cierre de su dominio aproximado, pero el editor guarda ese resultado junto a la curva y genera la malla por otra ruta. La validez del sólido STEP comprueba la pieza como conjunto y no cuenta los conductos libres. El caso de solapamiento real entre vecinos queda por reproducir. [mesh.rs, caras romas](/Users/operaciones/Proyectos/hmflow/crates/hmflow/src/mesh.rs:573) · [mesh.rs, validación de caras](/Users/operaciones/Proyectos/hmflow/crates/hmflow/src/mesh.rs:1282) · [blade_flow.rs](/Users/operaciones/Proyectos/hmflow/crates/hm-design/src/blade_flow.rs:259) · [project.rs](/Users/operaciones/Proyectos/hmflow/crates/hmflow/src/project.rs:419)

**Plan.** Comprobar finitud, área y orientación de las caras laterales después de ajustar contacto y mecanizado. Tratar explícitamente la unión intencional de caras en puntas redondeadas. Medir después la separación con el vecino girado un paso, con una comprobación de intersección en casos próximos al cierre. Reportar cara, estación y fibra para que el usuario pueda localizar el defecto. Probar anillo colapsado, anillo plegado, borde redondeado válido y álabe grueso con paso estrecho. Usar la misma evaluación geométrica para revisar el criterio de rodetes axiales e inductores, donde la validación actual usa el espesor nominal incluso en estaciones en que el perfil está afilado. [special_rotor.rs](/Users/operaciones/Proyectos/hmflow/crates/hm-design/src/special_rotor.rs:221)

## 8. Reducir la dependencia del muestreo en transiciones y gargantas · P2

Se estudió el rodete semiaxial de tres fibras de **360 m³/h, 15 m y 2900 rpm**, con ataque Bézier. Se mantuvo fija la geometría de diseño y se compararon el muestreo de producción y dos refinamientos longitudinales. La malla conservó 13 puntos de cubo a tapa y subdividió cada intervalo de producción en 1, 2 y 4. El paso nominal usó 49, 97 y 193 estaciones conformes, con 17 puntos transversales. [Prueba de malla](crates/hmflow/src/mesh.rs:2029) · [Prueba de paso](crates/hm-design/src/blade_flow.rs:485)

**Malla de metal.** La garganta mínima es el menor valor entre las secciones de cubo, media y tapa. Cada valor mide la distancia entre el canto de salida y la cara de presión del álabe vecino. Los cambios de punta, espesor y garganta son el máximo entre esas tres secciones para cada salto de refinamiento. Todas las magnitudes geométricas están en mm. [Medición de garganta](crates/hmflow/src/mesh/outlet.rs:188)

| Configuración en salida | Espesor en punta media ×1 → ×2 → ×4 | Garganta mínima ×1 → ×2 → ×4 | Δ punta ×1→×2 / ×2→×4 | Δ espesor ×1→×2 / ×2→×4 | Δ garganta ×1→×2 / ×2→×4 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Transición lineal del 2 % | 0 → 0 → — | 19,067108 → 19,066853 → — | 0,000221 / — | 0,000220 / — | 0,000664 / — |
| Limado de succión, 8 % en cubo y 13 % en tapa | 1,071137 → 1,071137 → 1,071137 | 19,105387 → 19,104677 → 19,104673 | 0,000009 / 0,000011 | 0,000009 / 0,000004 | 0,000742 / 0,000271 |
| Recorte sobre la salida inclinada | 3,997579 → 3,996922 → 3,995137 | 18,904305 → 18,904278 → 18,904388 | 0,001480 / 0,003121 | 0,000657 / 0,001785 | 0,000343 / 0,000521 |

La transición del 2 % fue rechazada en ×4 por un pliegue de la cara de succión en la estación 959 junto a la tapa. La garganta del recorte inclinado varió menos de 0,001 mm, aunque el desplazamiento de su punta aumentó en el segundo refinamiento. El cero en la punta media del perfil lineal corresponde al cierre de diseño.

**Paso nominal.** Se recuperó el caudal por integración trapezoidal de la velocidad meridional en cada fila, con **14,40672 L/s** como referencia por paso. El error máximo recorre todas las filas. Los cambios RMS de velocidad absoluta y presión total comparan nodos comunes entre niveles. La fila de salida inclinada usa el dominio hidráulico nominal de ese rodete.

| Configuración | Error máximo de caudal 49 → 97 → 193 | Error de caudal en salida 49 → 97 → 193 | Δ velocidad RMS, m/s | Δ presión total RMS, kPa |
| --- | ---: | ---: | ---: | ---: |
| Transición del 2 % | 3,276 % → 1,884 % → 1,405 % | 2,368 % → 1,884 % → 1,405 % | 0,252 / 0,267 | 9,987 / 7,634 |
| Limado asimétrico | 3,276 % → 1,661 % → 0,824 % | 0,513 % → 0,317 % → 0,205 % | 0,081 / 0,043 | 5,740 / 3,247 |
| Salida inclinada | 3,276 % → 1,661 % → 0,824 % | 0,293 % → 0,210 % → 0,154 % | 0,080 / 0,042 | 5,735 / 3,244 |

El caso del 2 % sigue siendo sensible al muestreo. El cambio de velocidad aumentó de 0,252 a 0,267 m/s y la malla más fina fue rechazada. El conducto recto de altura variable recuperó la velocidad (Q/A), la presión estática de Bernoulli y la presión total constante en los tres niveles. [Referencia analítica](crates/hm-design/src/blade_flow.rs:599)

Reproducción: `cargo test --manifest-path crates/hmflow/Cargo.toml measure_edge_sampling_convergence -- --nocapture` y `cargo test -p hm-design --lib blade_flow::tests -- --nocapture`.

## 9. Verificar el STEP dentro de su alcance actual · P2

Se exportaron y reabrieron con OpenCascade el rodete radial de **120 m³/h, 45 m y 2900 rpm** y el **4HH 1800**, con un filete de 1,2 mm en el montaje del cubo y la cara exterior de la tapa editada. Ambos usaron álabes cilíndricos y los perfiles de borde admitidos por el exportador. Las comprobaciones de sólido único válido, diámetro exterior y agujero del eje pasaron en ambos casos. [Exportación desde la malla](crates/hmflow/src/mesh.rs:198) · [Casos de prueba](crates/hmflow/src/project.rs:1270)

**Caras y espesor.** En un álabe de cada rodete se trazaron 164 sondas por sección, al 15, 50 y 85 % de cubo a tapa. La mitad se evaluó en estaciones de la malla y la otra mitad entre estaciones, sobre sus triángulos. Se omitió alrededor del 5 % de las filas en cada extremo. La sonda va de presión a succión y cruza las superficies del STEP reabierto. La desviación de cara es el desplazamiento medido sobre esa recta. El cambio de espesor es la diferencia entre los dos desplazamientos firmados. [Medición en la malla](crates/hmflow/src/mesh/step_audit.rs:12) · [Sondas del STEP](crates/hm-cad-occt/src/impeller.rs:190)

**Garganta y periodicidad.** Los tres cortes de descarga se hicieron en planos comunes perpendiculares al eje, con un arco a 0,05 mm por dentro del radio exterior. La garganta es la distancia mínima de ese arco entre presión y succión al perfil de presión vecino, en el mismo plano. Se usó la sección triangulada de la malla y la curva del B-rep reabierto. En cada plano se clasificaron los intervalos de la circunferencia completa para contar los pasos libres y comprobar la repetición angular de sus bordes.

| Rodete | Sección | Desv. máx. presión, mm | Desv. máx. succión, mm | Δ espesor máx., mm | Garganta malla → STEP, mm | Pasos libres |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Radial estándar | 15 % | 0,092564 | 0,088677 | 0,004761 | 24,223063 → 24,186699 | 7 |
| Radial estándar | 50 % | 0,089739 | 0,086280 | 0,005766 | 23,869576 → 23,825105 | 7 |
| Radial estándar | 85 % | 0,091608 | 0,088130 | 0,006739 | 23,513214 → 23,461700 | 7 |
| 4HH con contorno editado | 15 % | 0,287280 | 0,274468 | 0,015597 | 46,700386 → 46,676675 | 6 |
| 4HH con contorno editado | 50 % | 0,285162 | 0,272598 | 0,015350 | 46,267094 → 46,249966 | 6 |
| 4HH con contorno editado | 85 % | 0,287970 | 0,275405 | 0,015312 | 45,833931 → 45,822335 | 6 |

En las estaciones de la malla, las caras se separaron del STEP menos de **0,00012 mm**. La mayor desviación de cada sección apareció entre las filas 40 y 42 de 90 intervalos. El STEP redujo la garganta en las seis secciones. Las diferencias máximas fueron **0,052 mm** en el radial estándar y **0,024 mm** en el 4HH. El error de repetición angular, expresado como longitud de arco, quedó por debajo de **0,001 mm** en todos los cortes. La aceptación para fabricación requiere tolerancias del plano de la pieza.

Para reproducir el ensayo con OpenCascade enlazado, ejecutar `cargo test --manifest-path crates/hmflow/Cargo.toml export -- --nocapture` y buscar las seis líneas `step_fidelity`.

## Qué se verificó

- Pasaron 28 pruebas de geometría, 3 del solucionador de flujo, 3 de perfiles de borde y la prueba de área del ataque curvo.
- Pasaron 9 pruebas de malla de la aplicación y la prueba del editor que genera perfiles personalizados, calcula el paso y reabre el proyecto. También pasó la prueba del contorno de material personalizado. Los registros confirmaron que se ejecutaron las dos escrituras STEP radiales con OpenCascade. En el primer intento, las pruebas STEP fallaron porque el directorio temporal de ejecución ya no existía. Se repitieron con un directorio persistente.
- Una sonda temporal ejecutó la expresión de respaldo de espesor y llamó directamente a las funciones de diseño, meridiano y paso hidráulico. De ahí salen las cifras y comparaciones de los apartados 1, 2, 4 y 5. La sonda del diámetro prueba la expresión aislada. La del borde curvo mide curva contra cuerda. La del recorte compara el solucionador al alternar únicamente el indicador. Quedan como pruebas de integración propuestas las comparaciones entre superficies en una misma sección física y las mediciones de fidelidad dimensional dentro del STEP.

## Secuencia de implementación

1. Corregir el pánico por diámetro pequeño en un cambio aislado y añadir una regresión desde la entrada de malla.
2. Resolver el nacimiento curvo por fibras y la invariancia de la sección cilíndrica al perfilar los bordes. Son cambios distintos y deben tener casos geométricos de referencia propios.
3. Alinear espesor nominal y dominio de flujo con la geometría elegida. Etiquetar las métricas radiales del informe y establecer qué resultados representan la pieza mecanizada.
4. Extender las validaciones de caras y de paso libre. Ejecutar la matriz de regresión con tres y cinco fibras, cubo al eje, perfil corto, corte meridional, reapertura de proyecto y un rodete especial.
5. Medir convergencia y fidelidad del STEP sobre la geometría estabilizada. Ajustar muestreo e interpolación según las diferencias medidas.

## 10. Completar el flujo de diseño del rodete mixto

HMFlow ya tiene una base semiaxial. En una comprobación con 360 m³/h, 15 m y 2900 rpm, el motor obtuvo *nq* = 120,32, radios de salida de 61,71 mm en el cubo y 81,60 mm en la tapa, y tres fibras al seleccionar forma automática. La prueba existente también verifica la continuidad en la descarga y la inclinación del meridiano. El objetivo propuesto es completar la cadena desde el punto de diseño hasta un rodete mixto exportable, con una misma geometría para dimensionamiento, álabes y verificaciones. [Prueba semiaxial de HMFlow](/Users/operaciones/Proyectos/hmflow/crates/hm-design/tests/design.rs:2727)

El flujo de trabajo separa la selección inicial de la familia por velocidad específica, el dimensionamiento, el diseño meridional, las líneas medias y el perfilado de los álabes.

### 10.1 Mostrar la familia sugerida y la descarga que realmente se genera

**Brecha.** En HMFlow el tipo de rodete es radial por defecto y la elección **Flujo mixto** se guarda por separado de la forma del álabe. El cálculo automático de la forma puede producir álabes libres 3D en ambas familias. En la rama semiaxial, con *nq* ≤ 40 y sin radio de salida impuesto, los dos radios de descarga coinciden. Ese mismo umbral bloquea el radio de cubo manual, incluso si se ha elegido forma libre 3D. Por lo tanto, seleccionar la aplicación todavía puede producir una descarga radial. [Selección del tipo de rodete](/Users/operaciones/Proyectos/hmflow/crates/hm-design/src/lib.rs:1324) · [Reglas de salida](/Users/operaciones/Proyectos/hmflow/crates/hm-design/src/lib.rs:2846)

**Plan y aceptación.** Mostrar *nq*, familia sugerida, familia elegida y geometría de salida efectiva. Separar en las validaciones el rango de aplicación de la correlación hidráulica y la compatibilidad de la forma 2D o 3D con el canal. Antes de ampliar el intervalo semiaxial, comprobar qué diseños admiten una descarga oblicua válida usando sus dimensiones efectivas. Probar el caso de referencia y puntos a ambos lados de *nq* = 40. En cada caso deben quedar visibles los radios, el ancho y la dirección meridional resultantes. Una configuración incompatible debe indicar la restricción geométrica que incumple.

### 10.2 Dimensionar el canal meridional con una salida diagonal editable y coherente

**Brecha.** HMFlow ya permite editar las paredes de cubo y tapa. Las dimensiones iniciales del semiaxial siguen una relación empírica entre radios, un ancho de salida y una inclinación ligados a *nq*. Un radio de cubo escrito puede modificar el borde sin cambiar el triángulo que dimensiona el rodete. [Opciones del motor](/Users/operaciones/Proyectos/hmflow/crates/hm-design/src/lib.rs:1324) · [Construcción del meridiano](/Users/operaciones/Proyectos/hmflow/crates/hm-design/src/meridian.rs:1048)

**Plan y aceptación.** Conservar la propuesta automática como punto de partida y añadir un conjunto de cotas independientes para definir la descarga. Derivar de ellas el resto de magnitudes. Distinguir la inclinación **del borde de salida** de la dirección **del flujo meridional** con la que llegan las paredes. Añadir, como segundo modo de edición, una línea central y una ley de áreas para controlar la evolución de la sección. Ante cada cambio, recalcular el área efectiva, el bloqueo y las velocidades y ángulos de salida que dependan de esas dimensiones. Verificar continuidad con el caudal interno, paredes sin cruces y una transición suave desde la entrada axial. Probar una edición que reduzca el radio de salida del cubo y comprobar que el triángulo y la malla reflejen las mismas cotas.

**Implementación.** En **Meridiano → Edición del canal**, el modo **Línea central y ley de áreas** toma como referencia las secciones del canal automático entre el ojo y la descarga. El punto medio se puede arrastrar o desplazar en z y r. Las áreas al 25, 50 y 75 % se introducen como porcentajes del área geométrica de referencia en cada estación. El motor reconstruye cubo y tapa conservando la dirección transversal de cada sección de referencia y las cotas de entrada y descarga. El croquis muestra las secciones editables y sus áreas en mm². El mismo contorno alimenta el cálculo del ataque, las fibras y la malla.

### 10.3 Calcular líneas de corriente meridionales y triángulos por sección

**Punto de partida.** Antes del cálculo por áreas efectivas, HMFlow ubicaba las fibras interiores por interpolación geométrica entre cubo y tapa. Su cálculo de paso aplica un modelo potencial entre álabes sobre cada sección. El cálculo meridional obtiene la distribución de velocidad entre las paredes y las líneas de corriente que delimitan franjas de igual caudal. Los triángulos por sección incorporan el bloqueo y el deslizamiento. [Estaciones del canal](/Users/operaciones/Proyectos/hmflow/crates/hm-design/src/meridian.rs:511) · [Fibras y triángulos en HMFlow](/Users/operaciones/Proyectos/hmflow/crates/hm-design/src/geometry.rs:664)

**Plan y aceptación.** Incorporar una solución meridional para agua incompresible en el plano axial-radial. Usar su distribución de caudal y velocidad para ubicar secciones de diseño y evaluar los triángulos de ataque y descarga con los radios locales. En una primera aproximación se puede repartir caudal por área efectiva y contrastarlo después con la solución meridional. Añadir la prerrotación de entrada como extensión cuando el diseño requiera una velocidad tangencial de entrada distinta de cero. Verificar que la suma de franjas recupere el caudal interno, que los resultados converjan al refinar y que un cambio en el canal actualice las velocidades locales. Este nivel de análisis corresponde al diseño preliminar mediante flujo potencial. [Triángulo de entrada de HMFlow](/Users/operaciones/Proyectos/hmflow/crates/hm-design/src/lib.rs:194)

**Área efectiva.** El modelo integra el área libre y reparte el caudal con velocidad normal uniforme en cada estación. Sirve de referencia para el flujo potencial y de respaldo cuando la solución potencial o sus líneas medias resultan inviables. La vista meridional indica cuándo se aplica el respaldo y muestra la causa.

**Flujo potencial meridional.** El modelo axisimétrico incompresible resuelve la función de corriente mediante elementos finitos bilineales sobre el canal del rodete, incluido el borde de ataque curvo. Usa el mismo caudal interno y la misma distribución de área libre que el modelo de referencia. Fija el caudal acumulado en cero en el cubo y en Qth en la tapa, con velocidad normal a las secciones de ataque y descarga. De la diferencia de la función de corriente a través de cada franja obtiene su caudal y, al dividir por su área libre, su velocidad normal. Los triángulos usan los radios y velocidades locales, con la misma correlación de deslizamiento en descarga. El bloqueo queda fijado durante esta comparación y la velocidad tangencial de entrada es nula.

**Diseño y comparación en HMFlow.** Las líneas de corriente potenciales definen la posición de las fibras y las filas de la malla desde el ataque curvo hasta la descarga efectiva. Los triángulos locales fijan las condiciones hidráulicas de cada fibra. Si el ángulo de metal calculado en ataque cae por debajo de 5°, el generador aplica ese mínimo al metal y conserva el ángulo de flujo local. El cálculo entre álabes usa las franjas del mismo modelo que generó las fibras. **Geometría 2D → Meridiano** superpone las líneas de 25, 50 y 75 % de Qth de ambos modelos. **Triángulos por sección** abre en el modelo de diseño y muestra las diferencias de radio, Cm y ángulo de flujo en ataque y descarga.

Los casos siguientes se calcularon a 2900 rpm con la familia semiaxial seleccionada explícitamente. Los valores de Cm y Δβ corresponden a la línea del 50 % de Qth. El desplazamiento máximo compara las tres líneas a través de todas las estaciones. La última columna mide el cambio máximo de posición al pasar de 32 a 64 celdas transversales.

| Q (m³/h) | H (m) | nq | Cm ataque, área → potencial (m/s) | Cm descarga, área → potencial (m/s) | Δβ ataque / descarga (°) | Desplazamiento máx. (mm) | Cambio al refinar (mm) |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 360 | 15 | 120,32 | 8,700 → 9,053 | 6,269 → 6,403 | −0,206 / −0,537 | 6,597 | 0,012 |
| 120 | 32 | 39,35 | 4,177 → 4,079 | 3,469 → 3,459 | +0,866 / −0,011 | 6,528 | 0,040 |
| 120 | 30 | 41,30 | 4,573 → 4,413 | 3,559 → 3,655 | +0,290 / +0,111 | 3,747 | 0,012 |

La prueba con ataque curvo verificó que cada una de las cuatro franjas transporta Qth/4 y que editar el ataque cambia la velocidad local. El caso analítico de un conducto anular axial recuperó la distribución de velocidad uniforme al refinar. La sensibilidad indicada en la tabla corresponde al refinamiento transversal sobre las estaciones actuales del canal. La comparación se reproduce con `cargo test -p hm-design --lib compare_mixed_flow -- --nocapture`. [Solucionador potencial](crates/hm-design/src/meridional_potential.rs) · [Pruebas y triángulos](crates/hm-design/src/meridional_flow.rs)

### 10.4 Construir presión y succión sobre las mismas líneas de diseño

**Estado.** HMFlow integra las líneas medias sobre el flujo meridional activo y genera ambas caras a partir de sus filas. Las fibras nacen sobre el ataque curvo y llegan a la descarga efectiva. Queda incorporar el recorte de descarga al modelo entre álabes. [Ataque curvo](#2-llevar-el-borde-de-ataque-curvo-a-las-fibras-y-la-malla--p1) · [Paso mecanizado](#4-distinguir-el-paso-nominal-del-paso-mecanizado--p1)

**Plan y aceptación.** Hacer nacer las líneas de diseño en el borde curvo y terminar en la descarga oblicua efectiva. A partir de esas líneas, derivar presión, succión, espesor y garganta con las mismas referencias geométricas para vista 3D y paso hidráulico. Aplicar las comprobaciones de los apartados 2, 4, 6, 7 y 8. Un cambio de ataque debe aparecer en la posición del metal y en el área local. Un cambio de salida debe reflejarse en la garganta mecanizada. Validar continuidad de caras, espesor y espacio libre con el álabe adyacente antes de aceptar el diseño.

### 10.5 Exportar y verificar el sólido semiaxial

**Brecha.** La aplicación previsualiza los álabes libres 3D y habilita STEP desde la interfaz para rodetes hidráulicos con forma cilíndrica 2D y bordes estándar. El sólido semiaxial de material ya tiene una ruta experimental. [Límite de STEP en HMFlow](/Users/operaciones/Proyectos/hmflow/crates/hmflow/src/project.rs:761) · [Prototipo de SolidCore](experiments/solidcore/README.md#rodete-semiaxial)

**Plan y aceptación.** Llevar a CAD las caras y contornos de la geometría semiaxial. Resolver cierres de ataque y salida, uniones con cubo y tapa y la descarga oblicua. Reabrir el STEP y verificar sólido único válido, continuidad de las raíces, cantidad de álabes y pasos libres. Comparar radios de cubo y tapa, ancho de salida, espesor y garganta contra el diseño y la malla, con tolerancias explícitas. La exportación del dominio fluido para un solver externo puede seguir como entregable aparte.

El plan de visualización, selección y rendimiento del impulsor se registra en [Visor 3D](visor3d.md).

### Orden recomendado para completar el flujo mixto

1. **Dimensionamiento y geometría base.** Hacer explícita la salida efectiva, permitir su edición coherente y corregir la correspondencia del ataque curvo con las fibras. Usar el caso de 360 m³/h, 15 m y 2900 rpm como referencia inicial y añadir un caso próximo al umbral actual.
2. **Coherencia hidráulica.** Recalcular triángulos con el canal efectivo, resolver la distribución meridional y comprobar que paso, espesor y garganta se refieran a la misma geometría.
3. **Entrega CAD.** Construir y reabrir el STEP mixto. Dar por cerrado el alcance principal cuando ese sólido, la malla y el modelo de diseño concuerden en las dimensiones verificadas. La prerrotación, los álabes partidos y las interfaces CFD pueden planificarse según los casos de uso que se quieran cubrir.
