---
id: nearby-distance
title: "Rule: nearby-distance"
aliases: [decouple-distance, bypass-distance]
summary: Planar pad-centre distance between pads in a bounded nearby decoupling group exceeds the declared maximum distance.
category: rule
---

# Rule: `nearby-distance`

## Problem / Symptom
Board verification detected a component pad (such as a bypass capacitor pad) placed farther from its paired IC supply pad than allowed by `(* nearby = "<limit>" *)`.

## Root Cause
Although the PCB netlist connectivity is electrically valid, the physical planar (XY) distance between the resolved pad centres on `board.kicad_pcb` exceeds the maximum distance declared on the `nearby` hub wire.

## Metric Details
- Pad centres are computed from each footprint's `(at x y rot)` placement and local pad `(at lx ly)` coordinates using KiCad's rotation convention.
- Distance is the 2D planar XY Euclidean distance between pad centres. Opposite-side pads (`F.Cu` vs. `B.Cu`) use XY projection and are explicitly flagged with `same_side: false` and layer info in JSON diagnostics.

## Remediation
1. Inspect the two component references, pad numbers, measured distance, and limit reported by `kinema check --stage equiv --json`.
2. Move the decoupling capacitor closer to the target IC supply pad on the PCB (or place it directly underneath on the opposite copper layer if appropriate).
3. Re-run `kinema check --strict`.

See also:
- [Connection Model, Nearby Pattern, and Decoupling](../guides/connection.md)
- [Rule: decouple-missing](decouple-missing.md)
