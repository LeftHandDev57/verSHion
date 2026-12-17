"""Read an existing annotated record or linear SBGN-PD pathway for the figure registry."""
import argparse
from hashlib import sha256
from importlib.metadata import version
import io
import json
from pathlib import Path
import subprocess
import sys
import tempfile

from defusedxml import ElementTree as ET


def pathway(data):
    root = ET.fromstring(data)
    for node in root.iter():
        node.tag = node.tag.split('}')[-1]
    maps = root.findall('map')
    if len(maps) != 1 or maps[0].get('language') != 'process description':
        raise ValueError("Expected one SBGN process description map")
    model = maps[0]
    glyphs = {g.get('id'): g for g in model.iter('glyph')}
    if None in glyphs or len(glyphs) != len(list(model.iter('glyph'))) or not 3 <= len(glyphs) <= 11:
        raise ValueError("Expected distinct glyph IDs in a chain of 2–6 entities")
    aliases = {port.get('id'): key for key, g in glyphs.items() for port in g.findall('port')}
    edges = {}
    for arc in model.iter('arc'):
        a, b = [aliases.get(arc.get(k), arc.get(k)) for k in ('source', 'target')]
        if a not in glyphs or b not in glyphs or a in edges or b in edges.values():
            raise ValueError("Branches, joins and unknown endpoints require a full pathway editor")
        process = glyphs[a].get('class') == 'process'
        if arc.get('class') != ('production' if process else 'consumption'):
            raise ValueError("Only consumption and production arcs are supported")
        edges[a] = b
    starts = set(glyphs) - set(edges.values())
    if len(starts) != 1 or len(glyphs) % 2 != 1:
        raise ValueError("Expected one open chain")
    current = starts.pop()
    entities = []
    kind = glyphs[current].get('class')
    if kind not in ('simple chemical', 'macromolecule'):
        raise ValueError("Use simple chemicals or macromolecules")
    for i in range(len(glyphs)):
        g = glyphs.get(current)
        if g is None or g.get('class') != ('process' if i % 2 else kind):
            raise ValueError("Expected alternating entities and processes of one glyph type")
        if i % 2 == 0:
            label = g.find('label')
            text = label.get('text', '') if label is not None else ''
            if not 1 <= len(text.strip()) <= 15 or len(text.splitlines()) != 1:
                raise ValueError("Supply a short label for each entity")
            entities.append(text)
        current = edges.get(current)
    if current is not None:
        raise ValueError("Unexpected trailing edge")
    return {'id': 'pathway-process', 'params': {'entities': '\n'.join(entities), 'glyph': kind.capitalize()}}


def feature_map(data, circular):
    from Bio import SeqIO
    record = SeqIO.read(io.StringIO(data.decode()), 'genbank')
    rows = []
    for feature in record.features:
        if feature.type == 'source':
            continue
        f = feature.location
        if f is None or len(f.parts) != 1 or f.strand not in (-1, 1):
            raise ValueError('Use the specialist renderer for compound or unstranded features')
        name = next((feature.qualifiers[k][0] for k in ('label', 'gene', 'locus_tag')
                     if feature.qualifiers.get(k)), feature.type)
        if not 1 <= len(name) <= 14 or len(name.splitlines()) != 1:
            raise ValueError("Use a label of 1–14 characters")
        rows.append(f"{int(f.start)},{int(f.end)},{'+' if f.strand == 1 else '-'},{name}")
    if not 1 <= len(rows) <= 10:
        raise ValueError('Native maps support 1–10 intervals. Use a specialist renderer for larger maps.')
    return {'id': 'dna-feature-map', 'params': {'features': '\n'.join(rows), 'length': len(record),
                                               'layout': 'Circular' if circular else 'Linear'}}


def specialist(data, engine, circular):
    """Independent reference export, never embedded into a saved question as raw XML."""
    with tempfile.TemporaryDirectory() as tmp:
        source = Path(tmp) / 'input.gbk'
        source.write_bytes(data)
        if engine == 'gbdraw':
            from Bio import SeqIO
            record = SeqIO.read(source, 'genbank')
            keys = sorted({f.type for f in record.features if f.type != 'source'})
            if not keys:
                raise ValueError("No annotated intervals to draw")
            subprocess.run([str(Path(sys.executable).with_name('gbdraw')),
                            'circular' if circular else 'linear', '--gbk', str(source),
                            '-o', 'diagram', '-f', 'svg', '-k', ','.join(keys),
                            *(['--labels', 'out'] if circular else ['--show_labels', 'all'])], cwd=tmp, check=True, timeout=90,
                           stdout=sys.stderr)
        else:
            import matplotlib as mpl
            mpl.use('Agg')
            from dna_features_viewer import BiopythonTranslator, CircularGraphicRecord
            from matplotlib import pyplot as plt
            from Bio import SeqIO
            mpl.rcParams['svg.hashsalt'] = 'vershion'
            kwargs = {'record_class': CircularGraphicRecord} if circular else {}
            graphic = BiopythonTranslator().translate_record(SeqIO.read(source, 'genbank'), **kwargs)
            ax, _ = graphic.plot(figure_width=9)
            ax.figure.savefig(Path(tmp) / 'diagram.svg', bbox_inches='tight', metadata={'Date': None})
            plt.close(ax.figure)
        files = list(Path(tmp).glob('*.svg'))
        if len(files) != 1:
            raise ValueError('Expected one SVG')
        svg = files[0].read_bytes()
        if ET.fromstring(svg).tag.split('}')[-1] != 'svg':
            raise ValueError('Invalid SVG export')
        return svg


def main():
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument('kind', choices=['sbgn', 'genbank', 'molecule'])
    cli.add_argument('file', type=Path)
    cli.add_argument('--circular', action='store_true')
    cli.add_argument('--reference', choices=['dna-features-viewer', 'gbdraw'])
    cli.add_argument('--output', type=Path)
    args = cli.parse_args()
    if args.file.stat().st_size > 16_000_000:
        cli.error('File exceeds 16 MB')
    data = args.file.read_bytes()
    evidence = {'file': args.file.name, 'sha256': sha256(data).hexdigest()}
    if args.reference:
        if args.kind != 'genbank' or not args.output:
            cli.error('Reference export requires genbank and --output')
        svg = specialist(data, args.reference, args.circular)
        with args.output.open('xb') as output:
            output.write(svg)
        print(json.dumps(dict(source=evidence, route=args.reference, version=version(args.reference),
                              svg_sha256=sha256(svg).hexdigest(), review='pending')))
        return
    if args.kind == 'sbgn':
        req = pathway(data)
    elif args.kind == 'genbank':
        req = feature_map(data, args.circular)
    else:
        from molecule import prepare
        source = data.decode()
        req = {'id': 'molecular-structure', 'params': {'source': source, 'drawing': prepare(source)}}
    print(json.dumps(dict(req, source=evidence)))


if __name__ == '__main__':
    main()
