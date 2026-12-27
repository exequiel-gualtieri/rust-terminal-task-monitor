<div align="center">

# Rust Terminal Task Monitor

**Mira qué está haciendo tu PC.** Un monitor de procesos animado para la terminal de Windows, con gráficas en braille, bloques y ASCII.

**[Pruébalo en la web](https://rust-terminal-task-monitor.netlify.app/es/)** · [English](README.md)

![El monitor en marcha](docs/demo.gif)

<sub>Interfaz real con procesos inventados. Se reproduce con <code>cargo run --example demo</code>.</sub>

</div>

- **Pensado para verse.** Las gráficas se mueven, las barras crecen y bajan, y el color dice qué va cargado antes de leer un número.
- **Detallado.** 2x4 puntos por carácter, con CPU y RAM leídas cuatro veces por segundo, y la GPU dos.
- **Prudente.** Solo lectura: no cierra procesos ajenos ni solicita permisos de administrador. No hay conexiones en segundo plano ni telemetría; solo descarga un módulo oficial cuando lo solicitas.
- **Sin dependencias de terceros.** Rust y las funciones de Windows.

## Instalar
Para Windows 10 y 11 de 64 bits. Descarga el `.zip` de la [última versión](https://github.com/exequiel-gualtieri/rust-terminal-task-monitor/releases/latest), descomprímelo y abre `taskmon.exe`. Para verlo en español, abre Ajustes (`S`) y elige Español, o ábrelo con `--lang es`. No está firmado, así que Windows puede mostrar un aviso la primera vez.

Para compilarlo necesitas [Rust](https://rustup.rs) 1.82 o posterior: `cargo build --release`.

## Usar
| Tecla | Acción |
|---|---|
| Flechas, `Re Pág` `Av Pág` `Inicio` `Fin`, rueda | Moverse por la lista |
| `C` `G` `M` `P` `N`, o clic en la cabecera | Ordenar por CPU, GPU, RAM, PID o nombre. Repite para invertir |
| `D` | Alternar puntos finos y bloques |
| `+` `-` | Ver menos o más tiempo |
| `S` | Panel lateral de ajustes (pantalla completa en ventanas estrechas). Flechas o clics; `S` o `Esc` lo cierran |
| `V` | Alternar vista simple (CPU y RAM) y completa (con GPU); desactiva también su muestreo |
| `Espacio` | Pausar |
| `A` | Solo ASCII |
| `Q` `Esc` `Ctrl+C` | Salir |

**Ajustes.** Idioma, colores (noche, ámbar, claro, alto contraste o Windows (CPU azul claro, RAM azul oscuro y GPU morada)), modo de las gráficas, tiempo visible, fluidez, intervalo de lectura y GPU. Se ven al instante y se guardan en `taskmon.ini`, junto a `taskmon.exe`. El programa crea ese archivo con los valores por defecto la primera vez que se abre; también puedes editarlo a mano, o borrarlo para empezar de cero.

`--smooth` mantiene siempre 30 fotogramas por segundo, con cerca del doble de CPU. El resto de opciones, con `--help`.

### Módulos opcionales (0.5.0)

En Ajustes (`S`), selecciona Disco o Red y Descargar. La barra refleja los bytes recibidos de verdad. El núcleo comprueba el SHA-256 exacto fijado al construir la versión oficial: rechaza archivos inválidos e instala solo el recurso compatible. Una vez instalado, elige Activar o Desactivar; el proceso propio de cada módulo se detiene al desactivarlo. El núcleo funciona sin conexión y sin módulos instalados. Los binarios opcionales viven en `modules/` junto a `taskmon.exe`. No hay registros, informes ni captura de tráfico. Disco muestra tasas agregadas de lectura/escritura física; Red muestra bajada/subida agregadas de interfaces activas (físicas o, si no hay, virtuales). No hay desglose por proceso. GPU sigue integrada.

Una compilación de desarrollo sin los hashes oficiales desactiva intencionadamente las descargas. El workflow de publicación compila los módulos primero, fija sus hashes en el núcleo y publica cada paquete separado. La prueba local con la opción de loopback nunca se incluye en la versión pública.

## Comparado con el Administrador de tareas

Versión candidata 0.5.0 (`module-preview`, sin descargas durante la medición), dos rondas emparejadas de 30 segundos por modo, el 27 de diciembre de 2026:

| Configuración | RAM Taskmon | RAM Administrador | Ahorro RAM | CPU Taskmon¹ | CPU Administrador¹ | Ahorro CPU |
|---|---:|---:|---:|---:|---:|---:|
| Núcleo (CPU/RAM/GPU) | 32,9 MiB | 217,7 MiB | 84,9 % | 17,16 % | 19,52 % | 12,1 % |
| Disco y Red activos | 49,1 MiB | 218,4 MiB | 77,5 % | 16,25 % | 19,57 % | 17,0 % |

¹ Porcentaje de un procesador lógico. Taskmon incluye su consola y los dos procesos de módulos cuando están activos; la RAM es el conjunto de trabajo medio sumado (puede contar páginas compartidas dos veces). Un PC con 14 procesadores lógicos, GPU activa, 15 FPS en reposo y Administrador de tareas abierto simultáneamente. La carga de fondo varió: son mediciones separadas, no demuestran que los módulos reduzcan CPU. No hay equivalencia de funciones ni se midió el compositor ni el trabajo de la GPU. Se puede reproducir con `tools\measure-modules.ps1` y los binarios candidatos con hashes fijados.

Todos los resultados, también los que gana el Administrador de tareas: [docs/benchmarks.md](docs/benchmarks.md) (en inglés).

## Licencia
Copyright © 2026 Exequiel Gualtieri. [AGPL-3.0-only](LICENSE), con las condiciones adicionales de [NOTICE](NOTICE): conservar la autoría, indicar que una versión está modificada y darle otro nombre.
