# Science figures in verSHion

The eight new generators use the same registry, editor, figure specs, SVG exports and PNG renderer as the existing catalog. The optional specialist tools run locally. No service or key is required. To open the local desktop build with the science environment, run the following from the repository root.

```sh
tools/science/vershion-figure --desktop
```

## Authoring

| Figure ID | Controls and scope |
|---|---|
| `molecular-structure` | Paste one SMILES or Molfile and click **Prepare with RDKit**. A Chemweave Molfile can be used here. RDKit checks the input and lays out the bonds, charges and stereochemistry. Save the prepared paths with the figure. |
| `lewis-vsepr` | Compare a flat electron-pair diagram with the existing VSEPR model coordinates for water, ammonia or methane. The key adds geometry and angle. Use the standalone Lewis and VSEPR figures for their full preset sets. |
| `lab-apparatus` | Select a measuring cylinder, beaker, mounted burette, digital balance or thermometer. Drag the liquid level. The burette reads down the scale. Student copies hide derived reading labels. A digital balance displays its given mass on both copies. |
| `science-comparison` | Reaction, evaporation, mixture, heat exchange between equal heat capacities, or liquid readings on a common scale. Click the second panel or use Progress. The optional SVG animation runs once to the selected frame. Print, reduced motion, PNG, PDF and the desktop preview use the static stage. These are teaching models, not kinetic simulations. |
| `science-callouts` | Enter up to seven point labels on a dimensioned rectangular specimen. Drag the anchors. The label rail sorts and spaces the names. |
| `dna-feature-map` | Linear or clockwise circular interval maps. Use up to ten intervals in zero-based, end-exclusive coordinates. The strand is explicit in the legend. Use the reference exporters for more complex records. |
| `pathway-process` | A linear process description with 2–6 named entities. The SBGN-ML importer accepts simple chemicals or macromolecules, process nodes and consumption/production arcs. Branches, modulation and mixed glyphs require a full editor such as CHISE. This importer redraws the chain and does not preserve source layout. |
| `feynman-diagram` | Native electron–muon scattering and electron–positron annihilation into a muon pair. Toggle particle labels. Time runs to the right. |

Every entry offers Light, Dark and Print plus an editable description. For a molecular structure, supply an accessible description of the actual visible bonds and labels. The generic default only describes the notation. Keep conclusions out of student descriptions. For measurement assessments requiring precise scale subdivisions use the dedicated instrument generators.

## Local Book Factory renderer

Set the existing build script's `--renderer` argument to the absolute path of `tools/science/vershion-figure`. The wrapper uses this checkout's compiled registry. Rebuild after changing Rust code or the embedded RDKit helper. A separate documentaSHion binary pinned to an older revision will continue to report its own catalog.

```sh
renderer="$PWD/tools/science/vershion-figure"
python3 -B tools/science/gallery.py target/science-gallery
"$renderer" --catalog
"$renderer" --describe science-comparison
echo '{"id":"molecular-structure","params":{"source":"Oc1ccccc1"}}' | "$renderer"
echo '{"id":"lab-apparatus","params":{"instrument":"Cylinder","volume":22.4},"source":"Chemistry 2e, page 52, image-049, final level"}' | python3 tools/science/review.py target/review-cylinder
echo '{"id":"science-comparison","params":{"model":"Reaction","animate":true},"source":"CHEM 11 section 2.2, symbolic AA + BB to 2 AB"}' | python3 tools/science/review.py target/review-reaction
```

Open `target/science-gallery/index.html` for 15 local examples, including all five motion modes.

The default command takes a single JSON request on stdin and writes SVG. `--png` writes a static raster. `--audit` includes the SVG, digest, normalized inputs, route, supplied source and model route, raster check, clipping, overlapping text and notes. For a custom structure, pass the input as `params.source`. The separate top-level `source` field records provenance. The local command prepares a custom structure when drawing data is absent. Replaying a saved layout works without Python. The source digest catches stale layouts. It does not certify the chemistry of third-party paths.

For the new types, `review.py` creates a fresh directory with `index.html`, separate SVG and PNG files, and private `evidence.json`. It preserves the entire request, including optional attribution, model route and author decisions. It also records the checkout, dirty state and binary digest. Keep the evidence with the production files and publish only reviewed assets. The page shows normal and narrow widths, all themes and the student/key pair where supported. Animated comparisons have synchronized playback and seeking. The static preview remains available. Existing reader controls can use the exported SVG animations through the Web Animations API.

Review is marked pending. Check values, precision, labels, arrow directions, physical meaning, placement, alternative text and answer visibility against the actual prompt. Confirm the final integration at the intended reading width. The overlap detector examines text bounding boxes. It cannot infer chemistry from outlines, validate which answer the exercise expects or detect every line crossing. A successful export alone cannot close the review.

## Specialist imports

```sh
py=target/science-env/bin/python
"$py" -B tools/science/import_diagram.py molecule structure.mol | tools/science/vershion-figure --audit
"$py" -B tools/science/import_diagram.py sbgn pathway.sbgn | tools/science/vershion-figure --audit
"$py" -B tools/science/import_diagram.py genbank annotated.gbk --circular | tools/science/vershion-figure --audit
"$py" -B tools/science/import_diagram.py genbank annotated.gbk --reference dna-features-viewer --output target/linear.svg
"$py" -B tools/science/import_diagram.py genbank annotated.gbk --reference gbdraw --circular --output target/circular.svg
```

The reference SVGs are standalone specialist exports for comparison. Their layout is independent of the native figure controls. Inspect warnings and compare annotations against the source. Keep source attribution with any adaptation. The optional `preview.html` opens locally in a browser and uses SmilesDrawer for a quick structure preview. It is separate from the RDKit validation step. On the web build paste the prepared JSON from `molecule.py` into the drawing field. No external code runs when opening a saved figure.

## Local build and checks

```sh
uv venv target/science-env --python 3.12
uv pip install --python target/science-env/bin/python -r tools/science/requirements.txt
npm install --prefix target/science-web --ignore-scripts --no-audit --no-fund smiles-drawer@2.4.2
export PATH="$HOME/.cargo/bin:$PATH"
# PC2 uses GNU ld because mold is unavailable.
export RUSTFLAGS="-C link-arg=-fuse-ld=bfd" CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS=8
cargo build --locked --bin vershion --example vershion-figure
cargo test --locked --lib science::
target/science-env/bin/python -B tools/science/test_import.py
target/science-env/bin/python -B tools/science/test_bridge.py
RUSTFLAGS='' cargo check --locked --target wasm32-unknown-unknown --lib --bin vershion-web
```

Set `VERSHION_SCIENCE_PYTHON` for a different interpreter. On PC2 the full library test command uses `VERSHION_AI_REDRAW_ROUTE=own` for the existing mock editor test and `taskset -c 0-15` to keep hardware instruction counters on one core type. Both are test settings only.

The optional dependencies are installed under the ignored target directory. RDKit supplies the sample outline in `crates/figures/src/figures/science/sample.json`. Regenerate with `printf 'CC(C)O' | target/science-env/bin/python tools/science/molecule.py`. The native drawings are original implementations. Chemweave, CHISE, FeynDrawGram and Scientific Diagrams are references. No editor source or third-party diagram collection is bundled.
