# OpenSCAD Subset Importer for SolidCraft

![OpenSCAD Subset Importer overview](images/workshop-card.png)

Open `.scad` scripts directly in [SolidCraft](https://solidcraft.io/) as native B-rep solids and CSG features (`formats@0.2`) — clean-room Rust/WebAssembly, offline, and free of any GPL dependencies.

**Requires SolidCraft 0.68.0 or newer.** If the install fails, update SolidCraft first.

## Install

1. **SolidCraft Workshop:** Open **[OpenSCAD Subset Importer on SolidCraft Workshop](https://workshop.solidcraft.io/plugin/hainlein/openscad-import)** and click **Open in SolidCraft**.
2. **Or Install from URL:** In SolidCraft choose **Preferences › Plugins › Install from URL…** and enter:
   ```text
   Hainlein4711/solidcraft-openscad-import
   ```

The plugin runs offline in a WebAssembly sandbox and requests no folder access or network permissions.

## Supported OpenSCAD Subset (`openscad-import.import`)

Open any `.scad` file from **File › Open** (or **File › Import**) and choose **OpenSCAD (.scad)**:

- **3D Primitives:** `cube([x, y, z], center=...)`, `cylinder(h=..., r/d/r1/r2/d1/d2=..., center=...)`, `sphere(r/d=...)`
- **2D Extrusion:** `linear_extrude(height=..., center=...)` with `square()`, `circle()`, and `polygon(points=...)`
- **Transforms:** `translate([x, y, z])`, `rotate([rx, ry, rz])`, `rotate(a=..., v=...)`, `scale([sx, sy, sz])`
- **Booleans:** `union()`, `difference()`, `intersection()`
- **Language:** variables, math expressions & functions (`sin`, `cos`, `tan`, `sqrt`, `abs`, `min`, `max`, `pow`, `PI`, etc.), `if`/`else`, `for` ranges/vectors, `*` disable modifier, and `module` / `function` definitions

Unsupported constructs (`hull`, `minkowski`, `rotate_extrude`, `polyhedron`, `use`/`include`) are skipped safely and listed in the import report.

## In SolidCraft

![OpenSCAD Subset Importer in SolidCraft](images/in-app.png)

## Previews

| CSG `difference()` mounting block | Parametric `module` + `for` loop |
|---|---|
| ![Bracket difference preview](images/bracket-diff.png) | ![Parametric loop preview](images/parametric-loop.png) |

## Build & Test

```sh
./build.sh
```

## Works well with

- **[FDM Toolkit](https://workshop.solidcraft.io/plugin/hainlein/fdm-toolkit)** — Add fillets, heat-set inserts, and run printability preflight checks on imported `.scad` parts.
- **[Project Bundle Exporter](https://workshop.solidcraft.io/plugin/hainlein/project-bundle-export)** — Export imported designs directly as STL/OBJ meshes plus `BOM.csv` and `PRINT-NOTES.md`.
- **[Brackets](https://workshop.solidcraft.io/plugin/hainlein/brackets)** — Pair imported `.scad` components with parametric mounting brackets and DIN-rail clips.

## More plugins by hainlein

All free and open source:

- **Electronics:** [Enclosures](https://workshop.solidcraft.io/plugin/hainlein/enclosures), [Reference Parts](https://workshop.solidcraft.io/plugin/hainlein/reference-parts), [KiCad PCB Importer](https://workshop.solidcraft.io/plugin/hainlein/kicad-import), [OLED Mockup](https://workshop.solidcraft.io/plugin/hainlein/oled-mockup), [Rack Maker](https://workshop.solidcraft.io/plugin/hainlein/rack-maker), [Smart Home Mounts](https://workshop.solidcraft.io/plugin/hainlein/smarthome-mounts), [Fan & Airflow](https://github.com/Hainlein4711/solidcraft-fan-airflow)
- **Workshop:** [Brackets](https://workshop.solidcraft.io/plugin/hainlein/brackets), [Extrusion Kit](https://workshop.solidcraft.io/plugin/hainlein/extrusion-kit), [Wall Mounts](https://workshop.solidcraft.io/plugin/hainlein/wall-mounts), [Tool Inserts](https://workshop.solidcraft.io/plugin/hainlein/tool-inserts), [Workshop Jigs](https://workshop.solidcraft.io/plugin/hainlein/workshop-jigs), [Joinery](https://workshop.solidcraft.io/plugin/hainlein/joinery), [Vac Adapter](https://workshop.solidcraft.io/plugin/hainlein/vac-adapter), [Cable Chain](https://workshop.solidcraft.io/plugin/hainlein/cable-chain)
- **3D printing:** [FDM Toolkit](https://workshop.solidcraft.io/plugin/hainlein/fdm-toolkit), [FDM Mounts & Hardware](https://workshop.solidcraft.io/plugin/hainlein/fdm-mounts), [Project Bundle Exporter](https://workshop.solidcraft.io/plugin/hainlein/project-bundle-export), [ArcWeave](https://workshop.solidcraft.io/plugin/hainlein/arcweave), [ArcWeave Exporter](https://workshop.solidcraft.io/plugin/hainlein/arcweave-export)
- **Hobby:** [Board Game Inserts](https://workshop.solidcraft.io/plugin/hainlein/boardgame-inserts), [Keyboard Plates](https://workshop.solidcraft.io/plugin/hainlein/keyboard-plates), [KLE Keyboard Plate Importer](https://workshop.solidcraft.io/plugin/hainlein/kle-import), [Camera Rig](https://workshop.solidcraft.io/plugin/hainlein/camera-rig), [Astro Mounts](https://workshop.solidcraft.io/plugin/hainlein/astro-mounts), [FPV Parts](https://workshop.solidcraft.io/plugin/hainlein/fpv-parts), [Model Rocketry](https://workshop.solidcraft.io/plugin/hainlein/rocketry), [Sim Rig](https://workshop.solidcraft.io/plugin/hainlein/sim-rig), [Bike & Vanlife](https://workshop.solidcraft.io/plugin/hainlein/bike-vanlife), [Hydro & Aqua](https://workshop.solidcraft.io/plugin/hainlein/hydro-aqua)

## Feedback

Have a `.scad` construct you want supported next? Leave a comment on the [SolidCraft Workshop page](https://workshop.solidcraft.io/plugin/hainlein/openscad-import) or open an issue on [GitHub Issues](https://github.com/Hainlein4711/solidcraft-openscad-import/issues). Every comment is read and answered.

## Support

[![Ko-fi](https://img.shields.io/badge/Ko--fi-support-FF5E5B.svg?logo=ko-fi&logoColor=white)](https://ko-fi.com/hainlein) [![Buy Me a Coffee](https://img.shields.io/badge/Buy%20Me%20a%20Coffee-support-FFDD00.svg?logo=buy-me-a-coffee&logoColor=black)](https://www.buymeacoffee.com/spookyger0)

OpenSCAD Subset Importer is free and open-source (`MIT OR Apache-2.0`). If it saves you time or helps with your projects, you can optionally support its development on [Ko-fi](https://ko-fi.com/hainlein) or [Buy Me a Coffee](https://www.buymeacoffee.com/spookyger0).

## Licence

MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`).
