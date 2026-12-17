"""End-to-end checks for a built local science renderer and S3f review output."""
from hashlib import sha256
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

from review import BRIDGE, build, call


class Bridge(unittest.TestCase):
    def test_catalog(self):
        catalog = json.loads(subprocess.check_output([BRIDGE, '--catalog']))
        ids = [entry['id'] for entry in catalog]
        self.assertEqual(len(ids), len(set(ids)))
        self.assertTrue({'lab-apparatus', 'molecular-structure', 'science-callouts',
                         'lewis-vsepr', 'dna-feature-map', 'pathway-process',
                         'feynman-diagram', 'science-comparison', 'volume-by-displacement'} <= set(ids))

    def test_portable_molecule(self):
        for source in ('C[C@H](O)C(=O)O', '[NH4+].[Cl-]', 'Oc1ccccc1'):
            req = {'id': 'molecular-structure', 'params': {'source': source}}
            data = json.loads(call('--audit', req))
            self.assertEqual(data['route'], 'RDKit')
            saved = {'id': req['id'], 'params': data['params']}
            replay = subprocess.check_output([BRIDGE], input=json.dumps(saved).encode(),
                                             env=dict(os.environ, VERSHION_SCIENCE_PYTHON='/missing'))
            self.assertEqual(sha256(replay).hexdigest(), data['svg_sha256'])

    def test_invalid_requests(self):
        for req in [{'id': 'molecular-structure', 'params': {'source': 'C(C)(C)(C)(C)C'}},
                    {'id': 'lab-apparatus', 'params': {'volume': 500}},
                    {'id': 'dna-feature-map', 'params': {'features': '4,2,+,A'}}]:
            result = subprocess.run([BRIDGE], input=json.dumps(req).encode(), capture_output=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertFalse(result.stdout)

    def test_gallery_page(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)
            build({'id': 'science-comparison', 'params': {'animate': True},
                   'source': 'Illustrative reaction'}, out, gallery=(5, 15, 'Particle rearrangement'))
            page = (out / 'index.html').read_text()
            self.assertIn('<h1>Particle rearrangement</h1>', page)
            self.assertIn('../6/index.html', page)
            self.assertIn('id="seek"', page)
            self.assertIn('seek(duration)', page)
            out = out / 'static'
            out.mkdir()
            build({'id': 'lab-apparatus', 'source': 'Scale review'}, out, gallery=(3, 15, 'Cylinder'))
            page = (out / 'index.html').read_text()
            self.assertIn('alt="Cylinder with a magnified meniscus.', page)
            self.assertNotIn('id="seek"', page)

    def test_review(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp)
            build({'id': 'lab-apparatus', 'params': {'volume': 22.4},
                   'source': 'CHEM 11 measurement example, p. 52'}, out)
            data = json.loads((out / 'evidence.json').read_text())
            self.assertEqual(len(data['renders']), 6)
            for item in data['renders']:
                svg = (out / (item['stem'] + '.svg')).read_bytes()
                self.assertEqual(sha256(svg).hexdigest(), item['svg_sha256'])
                self.assertEqual(b'22.4 mL' in svg, item['stem'].startswith('key-'))


if __name__ == '__main__':
    unittest.main()
