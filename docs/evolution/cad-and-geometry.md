# Spacer plate: actual geometry, not a text export

Run `target/release/sinter demo cad` from the repository. A scripted provider
searches, describes cad.plate, requests a 5 mm bore, receives valid=false,
and requests 6 mm. Same gateway as an authorized model; the measurement
is **not** scripted. Both revisions remain available. No physical operation.

To generate a different spacer without any model or network, start from the
repository in Fish, editing the copied JSON before the final command:

```fish
set s "$PWD/target/release/sinter"
set example "$PWD/examples/spacer.json"
set demo (mktemp -d); or exit 1
cd "$demo"; or exit 1
$s init
cp "$example" requirements.json
$s plate requirements.json
```

```json
{"units":"mm","size":[60,40,4],"bore":6,"tolerance_mm":0.01}
```

Dimensions are X width, Y depth, Z height and centered through-bore
diameter. Units mm, cm or in; tolerance always mm. Sizes 1–500 mm;
diameter ≥0.5 mm and at most min(width,depth) minus 1 mm. Tolerance
0.001–0.1 mm. Missing dimensions or extra fields are errors. For a
configured model: `sinter task 'Build and inspect this spacer' --plate requirements.json --send-to "$SINTER_ENDPOINT"`.
Select only a sanitized operator-owned specification. Do not infer
dimensions from photos. Only this benign feature family is supported.

1. artifact::generate validates numbers. execution::geometry exposes
   /usr read-only, synthetic passwd and a fresh writable output directory
   to a fixed isolated Python program. No project or provider credential
   mount. Tested with /usr/lib/freecad/lib and FreeCAD 26.3.0 on Arch.
2. [plate.py](../../src/plate.py) creates editable Part::Box, Part::Cylinder
   and Part::Cut with center and height expressions. It saves plate.FCStd,
   plate.step and plate.stl. FCStd is the editable source; STL is not.
3. A second process reads the exports read-only without the target parameters.
   It measures the STEP bounding box, cylindrical face, center, volume, solids,
   shell closure and shape validity, and STL bounds, facets and solidity.
   Rust compares both bounds, bore, center, volume and topology. The SVG
   wireframe projects discretized STEP edges; it is not validation itself.
4. Each revision under the session artifacts/a-NNN directory has manifest.json,
   measured.json, requirements.json and preview.svg alongside exports.
   Manifest records file hashes, sizes, producer, call, prior ID, normalized
   parameters and validation. /artifacts checks hashes. No silent overwrite.

Observed: 60 × 40 × 4 mm, centered at (30,20), one valid closed solid,
6 mm bore, 9486.902664 mm³, closed 520-facet mesh. Both checked dimensions
and specified bore matched to 0.01 mm. No claim of full mesh fidelity,
manufacturability, material fit or safety. Same kernel for export/reimport,
not independent kernel certification. No arbitrary user CAD scripts,
foreign document loading, printer control or support for general assemblies.
