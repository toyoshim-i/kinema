---
id: component-missing
title: "Rule: component-missing"
summary: Component defined in circuit description does not exist on the PCB layout.
category: rule
---

# Rule: `component-missing`

## Problem / Symptom
During equivalence checking, a component defined in the Verilog circuit description could not be found on the PCB layout.

## Root Cause
1. A new component was instantiated in Verilog, but the updated netlist has not yet been imported into KiCad PCB Editor.
2. The component was unplaced or deleted from the PCB layout.
3. A footprint with the same UUID or reference designator exists on `board.kicad_pcb` but has KiCad's `board_only` attribute set, which marks mechanical-only items (mounting holes, fiducials, logos) excluded from board equivalence.

## Remediation

1. If the diagnostic hints that the footprint is marked `board_only` and it belongs to the Kinema netlist (for example, bare-copper SMD test pads or edge-connector fingers), remove `board_only` from the footprint's `(attr ...)` clause—for bare-copper netlist pads excluded from BOM/CPL exports, use `(attr smd exclude_from_pos_files exclude_from_bom)`.
2. Otherwise, export the netlist from kinema:
   ```bash
   kinema netlist -o board.net
   ```
   (or run `kinema sync`).
3. In KiCad PCB Editor, select **File -> Import -> Netlist...** and place the new component footprints on the board.

See also:
- [End-to-End PCB Design & Verification Workflow](../guides/workflow.md)
- [Component Identity & Refactoring](../guides/identity.md)
