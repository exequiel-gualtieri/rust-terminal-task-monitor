"""Rebuild the two desktop charts and the offline report from the measured pairs."""
import json
import math
from datetime import date
from html import escape
from pathlib import Path
from statistics import mean

DOCS = Path(__file__).resolve().parents[1] / "docs"
HOSTS = {"classic": "Consola clásica", "terminal": "Windows Terminal"}
LABELS = {f"0.{i}.0": f"0.{i}.0" for i in range(1, 7)}
LABELS.update(whole="Local · completo", current="Actual · repartido")
INK, SUB, LINE = "#f4f7ff", "#b2c2d7", "#304057"
TEAL, BLUE, ORANGE = "#58e3bd", "#a7b6ff", "#ffa28a"
WIDTH, HEIGHT = 1360, 966


def number(value, digits=1, signed=False):
    sign = "+" if signed and value > 0 else ""
    return sign + f"{value:.{digits}f}".replace(".", ",").replace("-", "−")


def pct(value, digits=1, signed=False):
    return number(value, digits, signed) + " %"


def read_report():
    report = json.loads((DOCS / "desktop-benchmark.json").read_text(encoding="utf-8-sig"))
    history = json.loads((DOCS / "benchmark-history.json").read_text(encoding="utf-8-sig"))
    for v in history["clean_versions"]:
        if v["id"] in LABELS and report["sha256"][v["id"]] != v["sha256"]:
            raise ValueError(f"Unknown binary for {v['id']}")
    if report["sha256"]["current"] != report["sha256"]["whole"]:
        raise ValueError("Both local modes must use the same binary")
    pairs = {}
    layouts = {}
    for row in report["rows"]:
        host, version, rnd = row["console"], row["version"], row["round"]
        key = host, version, rnd
        if key in pairs or row["grid"] != "88x30" or not 29.8 <= row["seconds"] <= 31:
            raise ValueError(f"Check duplicate, grid or duration for {key}")
        if layouts.setdefault(host, row["layout"]) != row["layout"]:
            raise ValueError(f"Geometry changed for {host}")
        for component in ("app", "host", "manager"):
            if not (0 < row[component+"Cpu"] <= 100 and row[component+"MiB"] > 0):
                raise ValueError(f"Invalid counter for {key}")
        pairs[key] = row
    expected = {(h, v, r) for h in HOSTS for v in LABELS for r in (1, 2)}
    if set(pairs) != expected:
        raise ValueError(f"Expected {len(expected)} distinct pairs, found {len(pairs)}")
    return report, pairs


def summarize(pairs):
    results = {}
    for h in HOSTS:
        for v in LABELS:
            rows = [pairs[h, v, i] for i in (1, 2)]
            entry = {}
            for unit in ("Cpu", "MiB"):
                total = mean(r["app"+unit] + r["host"+unit] for r in rows)
                reference = mean(r["manager"+unit] for r in rows)
                entry[unit] = total, reference, 100 * (1 - total/reference)
            results[h, v] = entry
    return results


def text(x, y, label, size=17, fill=INK, weight=400, anchor="start"):
    return (f'<text x="{x:.2f}" y="{y}" text-anchor="{anchor}" font-size="{size}" '
            f'font-weight="{weight}" fill="{fill}">{escape(label)}</text>')


def rect(x, y, w, h, color, radius=0):
    return f'<rect x="{x:.2f}" y="{y}" width="{w:.2f}" height="{h}" rx="{radius}" fill="{color}"/>'


def scale(low, high):
    rough = (high - low) / 5
    power = 10 ** math.floor(math.log10(rough))
    step = next(s * power for s in (1, 2, 2.5, 5, 10) if s*power >= rough)
    return [step*i for i in range(math.floor(low/step), math.ceil(high/step)+1)]


def chart(report, results, efficiency):
    if efficiency:
        title = "Ahorro de CPU y RAM"
        subtitle = "Frente al Administrador de tareas, un valor positivo indica ahorro y uno negativo, mayor consumo."
        legend = [("CPU", TEAL), ("RAM", BLUE)]
        values = [r[m][2] for r in results.values() for m in ("Cpu", "MiB")]
        ticks = scale(min(0, *values), 100)
    else:
        title = "Uso de CPU del equipo"
        subtitle = "Porcentaje de la capacidad total del equipo. Taskmon incluye el proceso y la terminal que dibuja la interfaz."
        legend = [("Taskmon + terminal", TEAL), ("Administrador de tareas", BLUE)]
        ticks = scale(0, max(max(r["Cpu"][:2]) for r in results.values()))
    stamp = date.fromisoformat(report["date"]).strftime("%d.%m.%Y")
    items = [
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{HEIGHT}" viewBox="0 0 {WIDTH} {HEIGHT}" role="img" aria-labelledby="name detail">',
        f'<title id="name">{title} · Taskmon</title><desc id="detail">{subtitle} Dos terminales y ocho configuraciones. Las dos últimas filas corresponden al mismo ejecutable local.</desc>',
        '<g font-family="Segoe UI, Arial, sans-serif" style="font-variant-numeric:tabular-nums">',
        rect(0, 0, WIDTH, HEIGHT, "#0b1423"),
        '<path d="M44 47h10l6-14 8 25 6-16 5 5h9" fill="none" stroke="#58e3bd" stroke-width="3" stroke-linejoin="round"/>',
        text(102, 52, "TASKMON    /    PRUEBAS DE RENDIMIENTO", 15, TEAL, 700),
        text(1314, 52, f"WINDOWS  {report['build']}     /     {stamp}", 15, SUB, 600, "end"),
        text(44, 106, title, 39, INK, 700),
        text(45, 141, subtitle, 19, SUB),
    ]
    for x, (label, color) in zip((46, 156 if efficiency else 286), legend):
        items.extend([rect(x, 174, 24, 10, color, 3), text(x+34, 185, label, 17, INK, 600)])
    if efficiency:
        items.extend([rect(267, 174, 24, 10, ORANGE, 3), text(301, 185, "Mayor consumo", 17, INK, 600)])
    items.append(text(1314, 185, "Media de 2 rondas de 30 s  ·  88 × 30 celdas", 17, SUB, 400, "end"))
    items.append(rect(30, 207, 1300, 635, "#111f32", 18))
    items.append(rect(31, 771, 1298, 63, "#133536", 9))
    items.append(text(53, 246, "Versión", 19, SUB, 600))
    for j, (version, label) in enumerate(LABELS.items()):
        y = 326 + 67*j + (8 if j >= 6 else 0)
        if j == 6:
            items.append(rect(51, y-40, 1258, 1, "#586c88"))
        items.append(text(53, y+6, label, 18, TEAL if version == "current" else INK, 600))
    for col, (host, heading) in enumerate(HOSTS.items()):
        left = 250 + col*545
        right = left + 401
        def pos(value):
            return left + (value-ticks[0])/(ticks[-1]-ticks[0]) * (right-left)
        items.append(text(left, 246, heading, 23, INK, 650))
        for tick in ticks:
            items.append(rect(pos(tick), 292, 1.5 if tick == 0 else 1, 532, "#657992" if tick == 0 else LINE))
            items.append(text(pos(tick), 278, pct(tick, 0 if efficiency else 2), 14, SUB, 500, "middle"))
        for j, version in enumerate(LABELS):
            y = 326 + 67*j + (8 if j >= 6 else 0)
            r = results[host, version]
            values = (r["Cpu"][2], r["MiB"][2]) if efficiency else r["Cpu"][:2]
            for i, value in enumerate(values):
                color = ORANGE if value < 0 else legend[i][1]
                cy = y - 11 + i*23
                label = pct(value, 1 if efficiency else 3, efficiency)
                items.append(f'<g><title>{heading} · {LABELS[version]} · {legend[i][0]} · {label}</title>')
                items.append(rect(min(pos(0), pos(value)), cy-6, abs(pos(value)-pos(0)), 12, color, 3))
                items.append(text(right+100, cy+6, label, 17, color, 600, "end"))
                items.append('</g>')
    items.append(text(45, 879, "La 0.1.0 aún no medía la GPU. Desde la 0.2.0 se activó la medición de GPU. Los módulos opcionales quedaron desactivados.", 17, SUB))
    items.append(text(45, 908, "Las dos filas locales usan el mismo binario. «Completo» actualiza toda la interfaz y «repartido» alterna gráficas y lista.", 17, SUB))
    footer = ("Ahorro = 100 × (1 − media de Taskmon con terminal / media del Administrador). RAM medida como conjunto de trabajo."
              if efficiency else f"CPU = 100 × tiempo de CPU / (tiempo transcurrido × {report['logical']} procesadores lógicos). El 100 % equivale a todo el equipo.")
    items.append(text(45, 937, footer, 16, SUB))
    items.append('</g></svg>')
    return "\n".join(items)


def report_html(report, results, graphics):
    """Keep both vector graphics and the per-round breakdown available offline."""
    panels, cards, tables = [], [], []
    for key, svg in graphics.items():
        name = "Uso de CPU" if key == "cpu" else "Eficiencia"
        # Unique accessible IDs when the standalone graphics share one document.
        embedded = svg.replace('id="name"', f'id="{key}-name"').replace('id="detail"', f'id="{key}-detail"')
        embedded = embedded.replace('labelledby="name detail"', f'labelledby="{key}-name {key}-detail"')
        panels.append(f'<section id="{key}" aria-label="{name}"><div class="scroll" tabindex="0">{embedded}</div></section>')
    for h, heading in HOSTS.items():
        cpu = results[h, "current"]["Cpu"]
        ram = results[h, "current"]["MiB"]
        delta = 100 * (1 - cpu[0]/results[h, "whole"]["Cpu"][0])
        def saving(v):
            color = TEAL if v >= 0 else ORANGE
            return f'<strong style="color:{color}">{pct(abs(v))} {"menos" if v >= 0 else "más"}</strong>'
        cards.append(f"""<article><h3>{heading}</h3>
        <dl><dt>CPU del equipo</dt><dd>{pct(cpu[0],3)} <small>frente a {pct(cpu[1],3)}</small></dd>
        <dt>RAM</dt><dd>{number(ram[0])} <small>frente a {number(ram[1])} MiB</small></dd></dl>
        <p>{saving(cpu[2])} de CPU y {saving(ram[2])} de RAM que el Administrador de tareas.</p>
        <p>Frente al repintado completo del mismo binario, {saving(delta)} de CPU.</p></article>""")
        lines = []
        for v, label in LABELS.items():
            samples = sorted((r for r in report["rows"] if r["console"] == h and r["version"] == v),
                             key=lambda r: r["round"])
            for sample in samples + [None]:
                readings = [sample] if sample else samples
                def avg(k):
                    return mean(r[k] for r in readings)
                cols = []
                for metric, digits in (("Cpu", 3), ("MiB", 2)):
                    app, host, ref = [avg(part+metric) for part in ("app", "host", "manager")]
                    for value in (app, host, app+host, ref):
                        cols.append(f'<td>{number(value,digits)}</td>')
                cols.append(f'<td>{pct(avg("systemCpu"))}</td>')
                name = str(sample["round"]) if sample else "Media"
                kind = 'class="sample"' if sample else 'class="avg"'
                lines.append(f'<tr {kind}><th scope="row">{label}</th><td>{name}</td>{"".join(cols)}</tr>')
        tables.append(f"""<section class="table" id="{h}"><h3>{heading}</h3>
        <div class="scroll" tabindex="0"><table aria-label="Desglose en {heading}">
        <thead><tr><th rowspan="2" scope="col">Versión</th><th rowspan="2" scope="col">Ronda</th>
        <th colspan="4" scope="colgroup">CPU del equipo (%)</th><th colspan="4" scope="colgroup">RAM (MiB)</th>
        <th rowspan="2" scope="col">Carga PC</th></tr>
        <tr>{'<th scope="col">Proceso</th><th scope="col">Terminal</th><th scope="col">Suma</th><th scope="col">Admin.</th>'*2}</tr></thead>
        <tbody>{"".join(lines)}</tbody></table></div></section>""")
    hashes = "".join(f"<li>{label} <code>{escape(report['sha256'][v])}</code></li>" for v, label in LABELS.items() if v != "whole")
    return f"""<!doctype html>
<html lang="es"><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>Taskmon · Uso de CPU y eficiencia</title>
<style>
*{{box-sizing:border-box}}html{{color-scheme:dark;scroll-padding:1rem}}
body{{margin:0 auto;padding:24px clamp(12px,3vw,44px) 48px;max-width:1450px;background:#080f1c;color:{INK};
font:16px/1.5 "Segoe UI",Arial,sans-serif;font-variant-numeric:tabular-nums}}
h1{{font-size:clamp(23px,3vw,36px);line-height:1.15;letter-spacing:-.03em;margin:8px 0 16px}}
h2{{margin:34px 0 8px;font-size:25px}}h3{{margin:0 0 12px;font-size:19px}}
p,small,dt,li{{color:{SUB}}}p{{margin:8px 0}}small{{font-size:15px}}
a{{color:{TEAL};text-underline-offset:4px}}header,nav,.tools{{display:flex;flex-wrap:wrap;align-items:center;gap:12px}}
header,.tools{{justify-content:space-between}}header{{margin-bottom:20px}}nav a,summary,label{{cursor:pointer}}
nav a{{text-decoration:none;font-weight:600;background:#16253c;border-radius:22px;padding:8px 16px}}
nav a:hover,nav a[aria-current]{{background:{TEAL};color:#092322}}:focus-visible{{outline:3px solid #ffdf97;outline-offset:3px}}
.scroll{{overflow-x:auto;border-radius:16px;border:1px solid #23354e}}svg{{display:block;width:100%;height:auto;min-width:1000px}}
.cards{{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,410px),1fr));gap:16px;margin-top:18px}}
article,details{{padding:20px clamp(16px,2vw,28px);background:#111f32;border:1px solid #253951;border-radius:16px}}
article p{{font-size:15px}}dl{{display:grid;grid-template-columns:auto 1fr;gap:6px 12px;margin:12px 0;border-block:1px solid #304057;padding:14px 0}}
dd{{margin:0;text-align:right;font-weight:600}}dd small{{font-weight:400}}.tools{{margin:32px 0 12px}}.tools h2{{margin:0}}
input{{accent-color:{TEAL};width:18px;height:18px;vertical-align:middle}}.table{{margin-top:22px}}
table{{width:100%;border-collapse:collapse;white-space:nowrap;background:#101d31;text-align:right;font-size:15px}}
tr>*{{padding:10px 12px;border-bottom:1px solid #2c3c55}}th:first-child{{text-align:left}}thead{{background:#1b2b44}}
thead th[colspan]{{text-align:center;color:{TEAL}}}tbody th{{font-weight:500;position:sticky;left:0;background:#101d31}}
tbody td:nth-child(5),tbody td:nth-child(9){{color:{TEAL};font-weight:600}}
tbody td:nth-child(6),tbody td:nth-child(10){{color:{BLUE}}}tbody tr:hover,tbody tr:hover th{{background:#1a3045}}
.sample{{font-size:14px;color:{SUB}}}body:not(:has(#rounds:checked)) .sample{{display:none}}
details{{margin-top:20px}}summary{{font-size:18px;font-weight:600}}li{{margin:10px 0}}code{{overflow-wrap:anywhere}}
.note{{font-size:14px}}.mobile{{display:none}}@media(max-width:1020px){{.mobile{{display:block}}nav a{{font-size:14px;padding:7px 12px}}}}
@media print{{nav,.tools label,.mobile{{display:none}}section[hidden]{{display:block}}.scroll{{overflow:visible}}svg{{min-width:0}}section,article{{break-inside:avoid}}table{{font-size:9px}}tr>*{{padding:3px}}}}
</style>
<body><header><h1>Taskmon y el Administrador de tareas</h1>
<nav aria-label="Gráficas"><a href="#cpu">CPU general</a><a href="#eficiencia">Eficiencia</a><a href="#datos">Datos</a></nav></header>
<p class="mobile">Desliza la gráfica para comparar las dos terminales.</p>
<main>{''.join(panels)}
<h2>Versión local con repintado repartido</h2>
<p>Media de las dos rondas frente al Administrador de tareas abierto al mismo tiempo en el mismo equipo.</p>
<div class="cards">{''.join(cards)}</div>
<div class="tools" id="datos"><h2>Datos por versión</h2><label><input id="rounds" type="checkbox"> Mostrar las rondas individuales</label></div>
<p class="note">La suma incluye Taskmon y su terminal. «Admin.» es el Administrador de tareas. «Carga PC» es la actividad de todo el sistema, incluida la de otras aplicaciones.</p>
{''.join(tables)}
<details open><summary>Cómo se hizo la comparación</summary>
<ul>
<li>Windows, compilación {report['build']}, {report['logical']} procesadores lógicos, {date.fromisoformat(report['date']).strftime('%d/%m/%Y')}. Dos pasadas en orden inverso y 30 segundos por pareja, con 4 segundos de estabilización tras colocar las ventanas. Un único Taskmon y el Administrador abiertos a la vez. Comprobaciones al inicio y cada 5 segundos de visibilidad, posición y ausencia de solapamiento.</li>
<li>Vista general de 88 × 30 celdas, intervalo de procesos de un segundo, sin modo fluido ni módulos. GPU habilitada desde la versión 0.2.0. Las dos últimas filas usan el mismo candidato local, con <code>--whole-frames</code> y con el repintado repartido predeterminado.</li>
<li>CPU por proceso = 100 × incremento del tiempo de CPU dividido por la duración real y por {report['logical']}. La carga del equipo usa los tiempos del sistema. Los contadores se basan en tiempo de procesador y pueden diferir de la lectura instantánea de Windows.</li>
<li>La consola clásica incluye conhost. Windows Terminal incluye WindowsTerminal y OpenConsole. Se excluyen el compositor, el consumo de GPU y el proceso de medición de las sumas de cada aplicación. RAM = media de siete muestras del conjunto de trabajo. Puede incluir páginas compartidas contadas en varios procesos.</li>
<li>Ahorro relativo = 100 × (1 − media de las sumas / media del Administrador de las mismas rondas). Las cifras de CPU y RAM son independientes. Los cálculos usan valores previos al redondeo de pantalla. Es una prueba local con solo dos rondas por caso. La carga, las versiones y los componentes de cada terminal pueden afectar al resultado.</li>
</ul></details>
<details><summary>Identificación de los ejecutables</summary><p>HEAD de referencia <code>{escape(report['head'])}</code> con cambios locales. Huellas SHA256 de los binarios medidos.</p><ul>{hashes}</ul></details>
</main>
<script>
function chartSelection() {{
  const id = location.hash === '#eficiencia' ? 'eficiencia' : 'cpu';
  if (location.hash === '#datos') return;
  for (const key of ['cpu', 'eficiencia']) {{
    document.getElementById(key).hidden = key !== id;
    const link = document.querySelector('nav a[href="#' + key + '"]');
    if (key === id) link.setAttribute('aria-current','page'); else link.removeAttribute('aria-current');
  }}
  window.scrollTo(0,0);
}}
window.addEventListener('hashchange',chartSelection);
chartSelection();
</script></body></html>"""


if __name__ == "__main__":
    report, pairs = read_report()
    results = summarize(pairs)
    graphics = {"cpu": chart(report, results, False), "eficiencia": chart(report, results, True)}
    page = report_html(report, results, graphics)
    for name, svg in graphics.items():
        (DOCS / f"comparativa-{name}.svg").write_text(svg, encoding="utf-8")
    (DOCS / "rendimiento.html").write_text(page, encoding="utf-8")
