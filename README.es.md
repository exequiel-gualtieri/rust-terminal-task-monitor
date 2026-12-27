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
Objetivo Windows 10/11 x64 (pendiente validación en un equipo Windows 10 real). Descarga el ejecutable portable de la [0.6.0 de prueba](https://github.com/exequiel-gualtieri/rust-terminal-task-monitor/releases/tag/v0.6.0) y ábrelo. La [última versión estable](https://github.com/exequiel-gualtieri/rust-terminal-task-monitor/releases/latest) sigue disponible en ZIP. Para verlo en español, abre Ajustes (S). El ejecutable no tiene firma Authenticode; Windows puede mostrar un aviso.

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

### Módulos opcionales (0.6.0 de prueba)

En Ajustes (S), selecciona Disco o Red y Descargar. La barra refleja los bytes recibidos. Los módulos tienen sus propias publicaciones en el [repositorio independiente de módulos](https://github.com/exequiel-gualtieri/rust-terminal-task-monitor-modules), vinculado como submódulo Git. El núcleo verifica la firma del catálogo de protocolo 1 con una clave pública integrada y comprueba SHA-256 antes de instalar y activar. No hay conexiones en segundo plano. Los colectores se detienen al desactivarlos; elige Desinstalar para retirar sus archivos y Descargar para obtener la versión compatible vigente. GPU sigue integrada. Sin informes, captura de tráfico ni permisos elevados.

La publicación principal solo contiene el EXE portable. Los módulos llevan versiones independientes. La 0.5.0 conserva sus archivos originales y no consume el nuevo catálogo. Las mediciones siguientes corresponden a la 0.5.0, no a una nueva medición de la 0.6.0.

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
