"""Fixed headless FreeCAD adapter. argv contains validated numeric JSON only."""
import sys

sys.path.insert(0, "/usr/lib/freecad/lib")
import FreeCAD as App
import Part
import Mesh
# FreeCAD initializes the interpreter namespace during import.
import json
import os
import math

if not os.path.exists("/part"):
    width, depth, height, bore = json.loads(sys.argv[1])
    doc = App.newDocument("Spacer")
    base = doc.addObject("Part::Box", "Stock")
    base.Length, base.Width, base.Height = width, depth, height
    drill = doc.addObject("Part::Cylinder", "Bore")
    drill.Radius = bore / 2
    drill.setExpression("Height", "Stock.Height + 2 mm")
    drill.setExpression("Placement.Base.x", "Stock.Length / 2")
    drill.setExpression("Placement.Base.y", "Stock.Width / 2")
    drill.setExpression("Placement.Base.z", "-1 mm")
    result = doc.addObject("Part::Cut", "Spacer")
    result.Base, result.Tool = base, drill
    doc.recompute()
    if not result.Shape.isValid():
        raise ValueError("invalid boolean")
    doc.saveAs("/out/plate.FCStd")
    result.Shape.exportStep("/out/plate.step")
    result.Shape.exportStl("/out/plate.stl", 0.05)
else:
    # No design parameters supplied to this second invocation.
    solid = Part.read("/part/plate.step")
    mesh = Mesh.Mesh("/part/plate.stl")
    box = solid.BoundBox
    holes = [f.Surface for f in solid.Faces if isinstance(f.Surface, Part.Cylinder)]
    if len(holes) != 1:
        raise ValueError("expected one cylindrical face")
    hole = holes[0]
    stats = dict(version=App.Version()[:3], size=[box.XLength, box.YLength, box.ZLength],
                 bore=hole.Radius * 2, volume=solid.Volume, solids=len(solid.Solids),
                 valid=solid.isValid(), closed=all(s.isClosed() for s in solid.Shells),
                 center=[hole.Center.x, hole.Center.y], facets=mesh.CountFacets,
                 mesh_closed=mesh.isSolid(), mesh_size=[mesh.BoundBox.XLength,
                 mesh.BoundBox.YLength, mesh.BoundBox.ZLength])
    with open("/out/measured.json", "x") as out:
        json.dump(stats, out, allow_nan=False)
    # Project the actual STEP edge polylines. Wireframe, not a fit test.
    def project(p):
        return ((p.x - p.y)*math.sqrt(3)/2, (p.x + p.y)/2 - p.z)
    lines = [[project(p) for p in edge.discretize(Deflection=0.025)] for edge in solid.Edges]
    xs, ys = zip(*(point for line in lines for point in line))
    scale = min(640/(max(xs)-min(xs)), 380/(max(ys)-min(ys)))
    with open("/out/preview.svg", "x") as out:
        out.write('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 720 480">'
                  '<rect width="720" height="480" fill="#101b29"/>')
        for line in lines:
            points = " ".join(f"{40+(x-min(xs))*scale:.3f},{30+(y-min(ys))*scale:.3f}" for x,y in line)
            out.write(f'<polyline points="{points}" fill="none" stroke="#71e4cb" stroke-width="2"/>')
        out.write(f'<text x="40" y="455" fill="white">STEP wireframe · {box.XLength:g} × {box.YLength:g} × {box.ZLength:g} mm · Ø {hole.Radius*2:g} mm</text></svg>')
