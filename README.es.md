<div align="center">

<img src="docs/logo.svg" alt="dotop" width="420">

### Monitor de tareas para la terminal, hecho con Rust

**Mira qué está haciendo tu PC.** Un monitor de procesos animado para la terminal de Windows, con gráficas en braille, bloques y ASCII.

**[Pruébalo en la web](https://rust-terminal-task-monitor.netlify.app/es/)** · [English](README.md)

![El monitor en marcha](docs/demo.gif)

<sub>Interfaz real con procesos inventados. Se reproduce con <code>cargo run --example demo</code>.</sub>

</div>

- **Pensado para verse.** Las gráficas se mueven, las barras crecen y bajan, y el color dice qué va cargado antes de leer un número.
- **Detallado.** 2x4 puntos por carácter, con CPU y RAM leídas cuatro veces por segundo, y la GPU dos.
- **Prudente.** Solo lectura: no cierra procesos ajenos ni solicita permisos de administrador. Sin telemetría, y solo usa la red cuando descargas un módulo opcional.
- **Sin dependencias de terceros.** Rust y las funciones de Windows.

## Instalar
Descarga el `.zip` de la [última versión](https://github.com/exequiel-gualtieri/rust-terminal-task-monitor/releases/latest), extráelo y abre `dotop.exe`. Para Windows 10 y 11 de 64 bits, aunque solo se ha probado en Windows 11. El programa no está firmado, así que Windows puede mostrar un aviso la primera vez. Para verlo en español, abre Ajustes (`S`).

Hasta la 0.9.0 el programa se llamaba `taskmon`. Para conservar tus ajustes y módulos, extrae la versión nueva en la misma carpeta. Después puedes borrar `taskmon.exe` y `taskmon.ini`. Los módulos siguen llevando `taskmon-module-` en su nombre.

Desde la 0.7.1, GitHub certifica que cada descarga se ha compilado a partir de este repositorio. Se comprueba con [GitHub CLI](https://cli.github.com): `gh attestation verify dotop.exe --repo exequiel-gualtieri/rust-terminal-task-monitor`.

Para compilarlo necesitas [Rust](https://rustup.rs) 1.82 o posterior. Clona con `git clone --recurse-submodules` y ejecuta `cargo build --release`.

## Usar
| Tecla | Acción |
|---|---|
| Flechas, `Re Pág` `Av Pág` `Inicio` `Fin`, rueda | Moverse por la lista |
| `C` `G` `M` `P` `N`, o clic en la cabecera | Ordenar por CPU, GPU, RAM, PID o nombre. Repite para invertir |
| `F` o `/` | Buscar por nombre o PID mientras escribes. `Intro` mantiene el resultado; `Esc` vuelve a la lista completa |
| `E` | Ordenar por la columna que añade un módulo |
| `+` `-` | Ver menos o más tiempo |
| `S` | Panel lateral de ajustes (pantalla completa en ventanas estrechas). Flechas o clics; `S` o `Esc` lo cierran |
| `V` | Alternar vista simple (CPU y RAM) y completa (con GPU); desactiva también su muestreo |
| `I`, o clic en la gráfica de CPU | Cada procesador lógico, velocidad, cachés y tiempo activo |
| `1` a `9`, o clic en su recuadro | Vista detallada de un módulo, si la tiene |
| `Espacio` | Pausar. También deja de leer |
| `Q` `Esc` `Ctrl+C` | Salir |

**Ajustes.** Idioma, colores (noche, ámbar, claro, alto contraste o Windows (CPU azul claro, RAM azul oscuro y GPU morada)), modo de las gráficas, tiempo visible, fluidez, intervalo de lectura, unidades (MiB/s o Mbit/s) y GPU. Se ven al instante y se guardan en `dotop.ini`, junto a `dotop.exe`. El programa crea ese archivo con los valores por defecto la primera vez que se abre; también puedes editarlo a mano, o borrarlo para empezar de cero.

`--smooth` mantiene siempre 30 fotogramas por segundo, con cerca del doble de CPU. El resto de opciones, con `--help`.

### Módulos
Los módulos añaden cosas al panel: actividad de disco, red y NPU, porcentajes grandes sobre los gráficos, un monitor de batería y lo que venga después. El programa funciona igual sin ellos y no conoce ninguno de antemano. En Ajustes (`S`), elige *Módulos disponibles* y después el que quieras. Cada uno tiene un interruptor, y una papelera que pregunta antes de quitarlo (es lo mismo que `X` dos veces).

Cada módulo es un programa aparte, de [su propio repositorio](https://github.com/exequiel-gualtieri/rust-terminal-task-monitor-modules), que es un submódulo Git de este (`modules-src`). Antes de instalarlo, dotop comprueba la firma de su ficha y el SHA-256 del archivo, y vuelve a comprobar el archivo cada vez que lo arranca. Los módulos funcionan sin permisos de administrador y se detienen al desactivarlos. Si uno falla, solo se detiene ese. Nada se descarga ni se actualiza por su cuenta.

Puedes escribir uno en cualquier lenguaje: solo tiene que imprimir líneas de texto. Se explica en [cómo hacer un módulo](docs/modules.md) (en inglés). Para probarlo, `dotop --local-modules CARPETA`.

## Comparado con el Administrador de tareas

El 27 de diciembre de 2026 probamos una **compilación local previa a la 0.7.0**. En cada fila comparamos dotop y su terminal con el Administrador de tareas abierto al mismo tiempo.

| Terminal | CPU de dotop con terminal | CPU del Administrador | RAM de dotop con terminal | RAM del Administrador |
|---|---:|---:|---:|---:|
| Windows Terminal | 0,177 % | 0,377 % | 161,1 MiB | 236,0 MiB |
| Consola clásica | 0,318 % | 0,390 % | 31,0 MiB | 235,7 MiB |

**Cómo lo medimos.** Hicimos dos rondas de 30 segundos por caso en un solo PC con Windows. Invertimos el orden en la segunda pasada. Ambas ventanas permanecieron visibles, sin solaparse. Usamos la vista general de 88 × 30 celdas, con monitorización de GPU, sin módulos y con una lectura de procesos por segundo.

- **CPU del equipo.** El 100 % equivale a los 14 procesadores lógicos del PC. Dividimos el tiempo de CPU consumido entre la duración real de la ronda y entre 14, y multiplicamos por 100.
- **RAM.** Promediamos siete muestras del conjunto de trabajo por ronda, una cada cinco segundos desde el inicio. La suma puede contar páginas compartidas más de una vez.
- **Alcance.** Sumamos a dotop el consumo de `conhost` o el de una sesión nueva de Windows Terminal con `OpenConsole`. Excluimos el trabajo de la GPU y del compositor del escritorio. Las cifras son medias de las dos rondas. No probamos a pantalla completa.

El Administrador de tareas ofrece más funciones. Consulta el [método y los resultados por versión](docs/benchmarks.md) (en inglés) y los [datos por ronda con las huellas SHA256](docs/desktop-benchmark.json).

## Iconos y fuente
dotop trae sus propios iconos y puntos, y no instala nada para ello. La consola clásica usa su fuente prestada mientras el panel está abierto, y Windows Terminal 1.22 o posterior guarda sus dibujos en la memoria de la ventana. *Fuente propia*, en Ajustes (`S`), quita las dos cosas.

Si tu Windows Terminal es la 1.21, o el PC no tiene tarjeta gráfica, hay una alternativa. Cierra todas sus ventanas y ejecuta una vez `dotop --setup-terminal` desde la consola clásica. Instala una fuente de símbolos de 37 KB para tu usuario, sin permisos de administrador, y añade un perfil *Task Monitor* que mantiene Cascadia Mono para las letras. `dotop --remove-terminal` lo deshace.

## Apoyar el proyecto
Es gratis y no tiene anuncios. Si te resulta útil, puedes invitarme a un café en [Ko-fi](https://ko-fi.com/gualtieri) o [PayPal](https://www.paypal.com/paypalme/gualtieridev).

## Licencia
Copyright © 2026 Exequiel Gualtieri. [AGPL-3.0-only](LICENSE), con las condiciones adicionales de [NOTICE](NOTICE): conservar la autoría, indicar que una versión está modificada y darle otro nombre.
