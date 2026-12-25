"""Generate an offline gallery of the new science controls with private evidence."""
from html import escape
from pathlib import Path
from argparse import ArgumentParser
import tempfile

from review import build

CASES = [
    ('Molecular stereochemistry', 'molecular-structure',
     {'source': 'C[C@H](O)C(=O)O', 'description': 'Three-carbon skeletal structure with a hydroxyl group on the middle carbon, a hashed wedge toward the methyl group behind the plane and a carboxyl group.'}),
    ('Lewis and spatial models', 'lewis-vsepr', {'molecule': 'H2O'}),
    ('Graduated cylinder', 'lab-apparatus', {'volume': 22.4}),
    ('Reading a burette', 'lab-apparatus', {'instrument': 'Burette', 'volume': 17.1}),
    ('Particle rearrangement', 'science-comparison', {'animate': True, 'model': 'Reaction'}),
    ('Evaporation', 'science-comparison', {'animate': True, 'model': 'Evaporation', 'count': 4}),
    ('Mixing', 'science-comparison', {'animate': True, 'model': 'Mixture', 'count': 4}),
    ('Thermal equilibrium', 'science-comparison', {'animate': True, 'model': 'Heat transfer'}),
    ('Changing volume', 'science-comparison', {'animate': True, 'model': 'Liquid level'}),
    ('Labels and dimensions', 'science-callouts', {}),
    ('Annotated intervals', 'dna-feature-map', {}),
    ('Circular map', 'dna-feature-map', {'layout': 'Circular'}),
    ('Process pathway', 'pathway-process', {}),
    ('Electron–muon scattering', 'feynman-diagram', {}),
    ('Annihilation', 'feynman-diagram', {'process': 'Electron–positron annihilation'}),
]


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    out = parser.parse_args().output
    if out.exists():
        parser.error('Choose a new directory')
    out.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=out.parent) as tmp:
        cards = []
        for i, (name, kind, params) in enumerate(CASES, 1):
            folder = Path(tmp) / str(i)
            folder.mkdir()
            source = 'Original verSHion teaching example · ' + name
            if name in ('Graduated cylinder', 'Changing volume'):
                source += ' · Readings from Chemistry 2e p. 52, image-049'
            build(dict(id=kind, params=params, source=source), folder, gallery=(i, len(CASES), name))
            stem = 'student' if (folder / 'student-light.png').exists() else 'figure'
            cards.append(f'<a href="{i}/index.html"><img src="{i}/{stem}-light.png" alt="">{escape(name)}</a>')
        (Path(tmp) / 'index.html').write_text(f'''<!doctype html><html lang="en"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>verSHion science figures</title>
<style>body{{font:17px/1.5 system-ui;color:#182d43;background:#edf3f7;margin:4vw auto;width:92%;max-width:1060px}}
main{{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,280px),1fr));gap:1rem}}
a{{background:white;border-radius:12px;padding:1rem;color:#006592;font-weight:600;text-decoration:none}}
a:hover,a:focus-visible{{outline:3px solid #007364}}img{{display:block;width:100%;height:210px;object-fit:contain;margin-bottom:1rem}}</style>
<h1>Science figures</h1><p>Open an example for its light, dark and print versions. Motion controls appear when reduced motion is off.</p>
<main>{''.join(cards)}</main></html>''')
        Path(tmp).rename(out)


if __name__ == '__main__':
    main()
