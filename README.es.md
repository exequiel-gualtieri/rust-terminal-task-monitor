<div align="center">

# Rust Terminal Task Monitor

**Mira qué está haciendo tu PC.** Un monitor de procesos animado para la terminal de Windows, con gráficas en braille, bloques y ASCII.

**[Pruébalo en la web](https://rust-terminal-task-monitor.netlify.app/es/)** · [English](README.md)

![El monitor en marcha](docs/demo.gif)

<sub>Interfaz real con procesos inventados. Se reproduce con <code>cargo run --example demo</code>.</sub>

</div>

- **Pensado para verse.** Las gráficas se mueven, las barras crecen y bajan, y el color dice qué va cargado antes de leer un número.
- **Detallado.** 2x4 puntos por carácter, con CPU y RAM leídas cuatro veces por segundo, y la GPU dos.
- **Prudente.** Solo lectura: no cierra procesos, no pide administrador, y no usa la red. El único archivo que escribe es el de sus ajustes.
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

## Comparado con el Administrador de tareas
Medido con la versión 0.1.0, que no leía la GPU.

| | CPU, parte de un núcleo | Memoria |
|---|---|---|
| Administrador de tareas | 8,6 a 9,5 % | 230 MB |
| Este monitor, **con la consola que lo dibuja** | 5,0 a 5,6 % | 24 MB |

Los dos a la vez en un PC con 14 procesadores lógicos, el 27 de diciembre de 2026: dos pruebas de 40 segundos para la CPU y otras aparte para la memoria (*working set*). El panel iba en la consola clásica a 15 fotogramas por segundo, su ritmo normal; sube a 30 mientras lo usas. No se midieron el trabajo de la GPU ni el trabajo del escritorio, y el Administrador de tareas hace muchas más cosas. El resultado cambia mucho según el estado del equipo: mide el tuyo con `tools\measure-cost.cmd`.

Todos los resultados, también los que gana el Administrador de tareas: [docs/benchmarks.md](docs/benchmarks.md) (en inglés).

## Licencia
Copyright © 2026 Exequiel Gualtieri. [AGPL-3.0-only](LICENSE), con las condiciones adicionales de [NOTICE](NOTICE): conservar la autoría, indicar que una versión está modificada y darle otro nombre.
