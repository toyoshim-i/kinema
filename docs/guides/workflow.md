---
id: workflow
title: End-to-End PCB Design & Verification Workflow
aliases: [stages, process, steps, sync]
summary: The 7-stage operational workflow from requirements, schematic SVG rendering, and headless KiCad board sync to verification and manufacturing sign-off.
category: guide
---

# End-to-End PCB Design & Verification Workflow

> [!NOTE]
> **Existing Project Migration (Step 0)**: If you are converting an existing KiCad project, follow the [KiCad Project Migration Guide](migration.md) first to extract footprints and pin UUIDs before starting Stage 1.

Kinema completely bypasses schematic capture: your Verilog description in `src/` is the single source of truth.

## Stage 1: Requirements & Part Selection
- Confirm voltages, interfaces, dimensions, and physical constraints with the human user.
- Prepare leaf modules in `lib/`. If a module is missing, draft it with:
  ```bash
  kinema gen-leaf <PART_NAME> --prefix <PREFIX> --footprint <FOOTPRINT>
  ```
- **Human Gate**: Confirm pin names, pad numbers, `etype`, `decouple` needs, and MPN before proceeding.

## Stage 2: Circuit Description
- Write modules in `src/`.
- Format and run static lint:
  ```bash
  kinema fmt
  kinema check --stage lint
  ```

## Stage 3: Visual Schematic Review (SVG)
- Generate schematic JSON with `kinema graph` and render SVG diagrams using the external `netlistsvg` tool (see [Schematic Diagram & SVG Generation](schematic.md) for per-module and flat views):
  ```bash
  kinema graph > target/graph.json
  netlistsvg target/graph.json -o target/schematic.svg --skin analog.svg
  ```
- **Human Gate**: Present the schematic SVG and bill of materials (BOM) to the human user for visual confirmation.

## Stage 4: Board & Design Rules Synchronization
- Generate `.kicad_pro` netclasses and `.kicad_dru` custom rules (including length, skew, and differential pair rules; see [Physical Design Rules](constraints.md)):
  ```bash
  kinema rules
  ```
- **Headless board sync (recommended for automation & CI)**:
  Preview additions, replacements, updates, removals, and stale connections without editing the board, then apply headlessly:
  ```bash
  kinema sync --dry-run
  kinema sync
  # or specify a board explicitly:
  kinema sync --board board.kicad_pcb
  ```
  `kinema sync` matches footprints by stable instance UUID, preserves placement, rotation, tracks, zones, graphics, and `board_only` mechanical features, resolves new/replaced footprints via `fp-lib-table` (including project-relative `${KIPRJMOD}` libraries), and aborts without writing if mappings conflict or libraries are unresolved.
- **Alternative KiCad GUI netlist import**:
  ```bash
  kinema netlist -o board.net
  ```
  In KiCad PCB Editor: **File → Import → Netlist...**, select `board.net`, choose **Match by: Timestamp / UUID**, click **Update PCB**, and save `board.kicad_pcb`.

### Footprint Attributes for Bare-Copper Netlist Pads
When modeling bare-copper PCB features as Kinema leaf modules so their nets are checked and routed (for example, SMD SWD test pads, edge-connector fingers, or net-ties) while excluding them from BOM and pick-and-place CPL exports:
- Use `(attr smd exclude_from_pos_files exclude_from_bom)` — **not** `board_only` — on footprints declared in Kinema that must participate in `kinema check --strict` board equivalence.
- KiCad's `board_only` attribute marks mechanical-only items absent from the schematic/netlist (mounting holes, fiducials, logos). Setting `board_only` on a Kinema component causes board equivalence to skip it and report [`component-missing`](../rules/component-missing.md).

## Stage 5: Placement & Routing
- Inspect components, net connectivity, and proximity groupings:
  ```bash
  kinema ir --json
  ```
- Place fixed connectors first, ICs second, bypass capacitors next to power pins third (respecting any `(* nearby = "<dist>" *)` limits), and passives last.
- Route tracks respecting `width`, `[rules.length.*]`, `[rules.skew.*]`, and `[rules.diffpair.*]` constraints.

## Stage 6: Unified Verification
Run verification across formatting, lint, pad-to-net equivalence, physical constraints, and KiCad DRC:
```bash
kinema check --strict
```
- If syntax/lint fails: fix `.v` (or rule definitions in `kinema.toml`).
- If equivalence fails (`net-partition-mismatch`, `component-missing`, etc.): run `kinema sync` (or re-import `board.net`).
- If physical checks fail (`nearby-distance`, `length-exceeded`, `skew-exceeded`, `diffpair-mismatch`) or KiCad DRC fails: adjust placement or copper routing on `board.kicad_pcb`.

## Stage 7: Manufacturing Deliverables
Once `kinema check --strict` passes with 0 errors:
```bash
kicad-cli pcb export gerbers -o build/gerber/ board.kicad_pcb
kicad-cli pcb export drill -o build/gerber/ board.kicad_pcb
kicad-cli pcb export pos --format csv -o build/cpl.csv board.kicad_pcb
```

See also:
- [Schematic Diagram & SVG Generation](schematic.md)
- [Physical Design Rules: Length, Skew, and Differential Pairs](constraints.md)
- [Connection Model, Nearby Pattern, and Decoupling](connection.md)
- [Core Design Principles](../guides/principles.md)
- [Language Syntax & Attributes](../guides/syntax.md)
- [Component Identity & Refactoring](../guides/identity.md)
