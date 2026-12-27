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

- **3D Primitives:** `cube`, `cylinder` (also as a cone), `sphere`, `polyhedron`
- **2D Outlines:** `square`, `circle`, `polygon` (with `paths`), `offset(r=... / delta=...)`, and 2D booleans
- **Extrusion:** `linear_extrude` (with `center`, `twist`, `scale`, `slices`) and `rotate_extrude` (with `angle`)
- **Hulls:** `hull()` and `minkowski()` in 2D and 3D
- **Transforms:** `translate`, `rotate`, `scale`, `mirror`, `resize`, `multmatrix` without skew
- **Booleans:** `union`, `difference`, `intersection`, `intersection_for`
- **Language:** variables and special variables (`$fn`, `$children`, your own `$...`), `module` and `function` definitions with recursion, `children()`, `if`/`else`, `for`, `let`, list comprehensions, vector maths, the usual maths and list functions, and the `*`, `!`, `#` and `%` modifiers

How round shapes come out:

- Circles, cylinders and spheres are true curves, whatever `$fn` says. The exception is a circle or cylinder with a low `$fn`: up to 8 sides it stays a polygon, so `$fn = 6` is a hexagon for a nut. **Keep as polygon up to $fn** in the import options changes the limit.
- Hulls of round parts that end up as a plate, a cone or a capsule are exact. Any other hull or Minkowski sum with round parts is made of flat facets, as in OpenSCAD, and the import report says so. **Facets on rounded hulls** sets how fine they are.

Not supported: `text`, `import`, `surface`, `projection`, `use` and `include`. They are left out, the rest of the design still opens, and the import report lists what is missing.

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
