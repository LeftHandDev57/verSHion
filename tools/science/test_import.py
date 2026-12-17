"""Offline smoke tests with illustrative records, no external accession lookup."""
import io
import json
import unittest
from Bio import SeqIO
from Bio.Seq import Seq
from Bio.SeqRecord import SeqRecord
from Bio.SeqFeature import SeqFeature, SimpleLocation
from rdkit import Chem

from import_diagram import feature_map, pathway, specialist
from molecule import prepare


def example():
    record = SeqRecord(Seq('N' * 4000), id='EXAMPLE', name='EXAMPLE', description='Illustrative coordinates')
    record.annotations.update(molecule_type='DNA', topology='circular', organism='Example')
    for i, start in enumerate((100, 1350, 2250)):
        record.features.append(SeqFeature(SimpleLocation(start, start + 500, strand=(-1)**i),
                              type='gene', qualifiers={'gene': ['Region' + str(i)]}))
    text = io.StringIO()
    SeqIO.write(record, text, 'genbank')
    return text.getvalue().encode()


class Imports(unittest.TestCase):
    def test_pathway(self):
        data = b'''<sbgn xmlns="http://sbgn.org/libsbgn/0.3"><map language="process description">
        <glyph class="simple chemical" id="a"><label text="Start"/></glyph>
        <glyph class="process" id="p"><port id="in"/><port id="out"/></glyph>
        <glyph class="simple chemical" id="b"><label text="End"/></glyph>
        <arc class="consumption" source="a" target="in"/>
        <arc class="production" source="out" target="b"/></map></sbgn>'''
        self.assertEqual(pathway(data)['params']['entities'], 'Start\nEnd')
        with self.assertRaises(ValueError):
            pathway(data.replace(b'production', b'inhibition'))

    def test_molecule(self):
        for source in ['CC(C)O', '[NH4+].[Cl-]', 'C[C@H](O)C(=O)O', 'Oc1ccccc1',
                       Chem.MolToMolBlock(Chem.MolFromSmiles('CCO'))]:
            self.assertEqual(prepare(source), prepare(source))
            self.assertTrue(json.loads(prepare(source))['paths'])
        with self.assertRaises(ValueError):
            prepare('C(C)(C)(C)(C)C')

    def test_native(self):
        self.assertIn('1350,1850,-,Region1', feature_map(example(), False)['params']['features'])

    def test_reference(self):
        for engine in ('dna-features-viewer', 'gbdraw'):
            for circular in (False, True):
                with self.subTest(engine=engine, circular=circular):
                    svg = specialist(example(), engine, circular)
                    self.assertIn(b'<svg', svg)
                    for name in (b'Region0', b'Region1', b'Region2'):
                        self.assertIn(name, svg, name.decode() + ' missing')


if __name__ == '__main__':
    unittest.main()
