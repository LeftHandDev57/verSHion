"""Convert one molecule to portable, inert drawing primitives. No SVG is trusted."""
import hashlib
import json
import sys
from xml.etree import ElementTree
from rdkit import Chem, rdBase
from rdkit.Chem.Draw import rdMolDraw2D as draw


def prepare(source):
    if not source.strip() or len(source.encode()) > 65536:
        raise ValueError("Supply one SMILES or Molfile below 64 KiB")
    if "\n" in source.strip():
        if "$$$$" in source or source.count("M  END") != 1:
            raise ValueError("Supply one Molfile")
        mol = Chem.MolFromMolBlock(source)
    else:
        opts = Chem.SmilesParserParams()
        opts.parseName = False
        opts.allowCXSMILES = False
        mol = Chem.MolFromSmiles(source.strip(), opts)
    if not mol or not 1 <= mol.GetNumAtoms() <= 120 or mol.HasQuery():
        raise ValueError("Expected a valid, fully specified structure of 1–120 atoms")
    drawer = draw.MolDraw2DSVG(480, 280)
    opt = drawer.drawOptions()
    opt.clearBackground = False
    opt.useBWAtomPalette()
    opt.bondLineWidth = 2.8
    opt.padding = 0.09
    drawer.DrawMolecule(mol)
    drawer.FinishDrawing()
    paths = []
    for node in ElementTree.fromstring(drawer.GetDrawingText()):
        if node.tag.split('}')[-1] != 'path':
            raise ValueError("Unsupported RDKit drawing primitive")
        style = dict(pair.split(':', 1) for pair in node.get('style', '').split(';') if pair)
        width = float(style.get('stroke-width', '0').removesuffix('px'))
        paths.append([node.attrib['d'], style.get('fill') != 'none', width])
    return json.dumps(dict(sha256=hashlib.sha256(source.encode()).hexdigest(),
                           version=rdBase.rdkitVersion, paths=paths), separators=(',', ':'))


if __name__ == '__main__':
    try:
        print(prepare(sys.stdin.read(65537)))
    except Exception as exc:
        sys.exit(str(exc))
