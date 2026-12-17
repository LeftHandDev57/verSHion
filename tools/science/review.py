"""Build a private S3f review directory from one science request on stdin."""
import argparse
from hashlib import sha256
import html
import json
from pathlib import Path
import subprocess
import sys
import tempfile
from xml.etree import ElementTree

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
BRIDGE = HERE / 'vershion-figure'


def call(option, req):
    return subprocess.check_output([BRIDGE, option], input=json.dumps(req).encode())


def build(req, out, gallery=None):
    if not req.get('source'):
        raise ValueError('Record the source page, file or original figure brief in source')
    catalog = json.loads(subprocess.check_output([BRIDGE, '--catalog']))
    spec = next((d for d in catalog if d['id'] == req.get('id')), None)
    if not spec or not any(p['key'] == 'theme' and p['type'] == 'Light|Dark|Print' for p in spec['params']):
        raise ValueError('Select a registered three-theme figure from --catalog')
    evidence = dict(request=req, renderer_sha256=sha256((ROOT / 'target/debug/examples/vershion-figure').read_bytes()).hexdigest(),
                    catalog_entry=spec, review='pending', renders=[])
    evidence['checkout'] = subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=ROOT, text=True).strip()
    evidence['dirty'] = bool(subprocess.check_output(['git', 'status', '--porcelain'], cwd=ROOT))
    rows = []
    animated = False
    params = req.get('params', {}).copy()
    for variant in (['student', 'key'] if spec['answer_pair'] else ['figure']):
        if spec['answer_pair']:
            params['show_answers'] = variant == 'key'
        for theme in ('Light', 'Dark', 'Print'):
            stem = variant + '-' + theme.lower()
            params['theme'] = theme
            result = json.loads(call('--audit', dict(req, params=params)))
            svg = result.pop('svg').encode()
            if sha256(svg).hexdigest() != result['svg_sha256']:
                raise ValueError("Inconsistent SVG digest")
            (out / (stem + '.svg')).write_bytes(svg)
            # Reuse the prepared layout on every replay, including the PNG.
            params = result['params'].copy()
            png = call('--png', dict(req, params=params))
            (out / (stem + '.png')).write_bytes(png)
            result.update(stem=stem, png_sha256=sha256(png).hexdigest())
            evidence['renders'].append(result)
            alt = html.escape(ElementTree.fromstring(svg).findtext('{http://www.w3.org/2000/svg}desc') or spec['title'])
            if spec['id'] == 'science-comparison' and b'@keyframes' in svg:
                # Native SVG only. Use inline copies so both sizes share playback controls.
                animated = True
                image = svg.decode()
                full = small = image
            else:
                full = f'<img src="{stem}.svg" alt="{alt}">'
                small = f'<img width="320" src="{stem}.svg" alt="">'
            views = (f'<div class="views"><div>{full}</div>'
                     f'<div class="narrow" aria-hidden="true">320 px{small}</div></div>')
            rows.append(f'<section><h2>{variant.title()} · {theme}</h2>{views}'
                        f'<details><summary>Static export</summary><img src="{stem}.png" alt="{alt}"></details></section>')
    controls = ''
    if animated:
        controls = """<div id="controls" hidden><button id="toggle">Play</button>
        <label>Progress <input type="range" min="0" max="100" value="0" id="seek"></label></div>"""
    (out / 'evidence.json').write_text(json.dumps(evidence, indent=2, ensure_ascii=False) + '\n')
    title = html.escape(spec['title'])
    nav = ''
    message = 'Pending review · Check source values and units, labels at both widths, reading order, print, motion and answer placement.'
    if gallery:
        i, count, name = gallery
        title = html.escape(name)
        prev = f'<a href="../{i-1}/index.html">← Previous</a>' if i > 1 else ''
        following = f'<a href="../{i+1}/index.html">Next →</a>' if i < count else ''
        nav = f'<nav><a href="../index.html">All figures</a>{prev}<span>{i} of {count}</span>{following}</nav>'
        message = html.escape(spec['description']) if not animated else 'Use Play or drag the slider to compare stages. Reduced motion shows the completed comparison.'
    (out / 'index.html').write_text(f'''<!doctype html><html lang="en"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>{title} · verSHion</title><style>body{{font:17px/1.5 system-ui;max-width:64rem;margin:2rem auto;padding:1rem;background:#e9eff4;color:#182d43}}
a{{color:#065880}}nav,.views{{display:flex;gap:1rem;align-items:center;flex-wrap:wrap}}nav{{justify-content:space-between;gap:.5rem;font-size:16px}}
.views>div:first-child{{min-width:0;flex:1}}.narrow{{width:320px;font-size:.9rem;color:#364858}}section{{padding:1rem;margin:1rem 0;border-radius:12px;background:white}}h2{{margin:0;font-size:1.2rem}}h1{{font-size:clamp(1.5rem,5vw,2.1rem);overflow-wrap:anywhere}}
@media(max-width:940px){{.narrow{{display:none}}section{{padding:.5rem}}body{{margin:.5rem auto;padding:.5rem}}}}
@media print{{nav,#controls,.narrow,details{{display:none}}section{{break-inside:avoid}}}}
#controls{{position:sticky;top:0;background:white;padding:1rem}}button{{font:inherit}}svg{{height:auto}}svg,img{{display:block;max-width:100%;margin:1rem 0}}summary{{cursor:pointer}}</style>
{nav}<h1>{title}</h1><p>{message}</p>
{controls}{''.join(rows)}<script>
const motion = document.getAnimations();
if (motion.length) {{
  const duration = motion[0].effect.getTiming().duration;
  const bar = document.querySelector('#seek');
  const button = document.querySelector('#toggle');
  document.querySelector('#controls').hidden = false;
  let playing = false;
  function pause() {{
    playing = false;
    for (const a of motion) a.pause();
    button.textContent = 'Play';
  }}
  function seek(t) {{ for (const a of motion) a.currentTime = t; }}
  function update() {{
    if (!playing) return;
    bar.value = motion[0].currentTime * 100 / duration;
    if (motion[0].currentTime >= duration) pause();
    else requestAnimationFrame(update);
  }}
  pause(); seek(duration); bar.value = 100;
  bar.oninput = () => {{ pause(); seek(bar.value * duration / 100); }};
  button.onclick = () => {{
    if (playing) return pause();
    if (+bar.value === 100) seek(0);
    button.textContent = 'Pause'; playing = true;
    for (const a of motion) a.play();
    requestAnimationFrame(update);
  }};
}}
</script></html>''')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('directory', type=Path)
    out = parser.parse_args().directory
    if out.exists():
        parser.error('Choose a new directory for this revision.')
    out.parent.mkdir(exist_ok=True, parents=True)
    with tempfile.TemporaryDirectory(dir=out.parent) as tmp:
        build(json.load(sys.stdin), Path(tmp))
        Path(tmp).rename(out)


if __name__ == '__main__':
    main()
