---
id: diffpair-mismatch
title: "Rule: diffpair-mismatch"
aliases: [diffpair-polarity, diffpair-gap, diffpair-width]
summary: Differential pair polarity is reversed at an endpoint, or routed copper width, gap, or intra-pair skew violates an opt-in [rules.diffpair.*] constraint.
category: rule
---

# Rule: `diffpair-mismatch`

## Problem / Symptom
Kinema detected a differential pair violation during lint or board verification:
- **Reversed polarity**: A positive (`_P`) net is connected to a complementary negative port (e.g. `DN`, `USB_DN`, `D_N`), a 2-pin series component crosses positive to negative across two pairs, or P/N pads are swapped on `board.kicad_pcb`.
- **Width / gap / skew violation**: Routed copper segments on a pair configured in `[rules.diffpair.<name>]` violate `min_width`, `max_width`, `min_gap`, `max_gap`, or `max_skew`.

## Root Cause
1. Polarity mismatch in `.v` (swapped `.DP`/`.DN` connections or crossed series resistors) or swapped pad assignments on `board.kicad_pcb`.
2. Routed track width or same-layer edge-to-edge gap between the P and N traces outside `pad_escape` violates the opt-in limits in `[rules.diffpair.<name>]`.

## Remediation
1. For **polarity reversal**, verify that `_P` connects to positive (`DP`/`D_P`) ports and `_N` to negative (`DN`/`D_N`) ports on both sides of any series resistors, then run `kinema sync` if the PCB is out of date.
2. For **width or gap violations**, inspect the reported pair, violated constraint, measured value, layer, and `(x, y)` coordinates in `kinema check --json`, then adjust trace routing on `board.kicad_pcb` (or tune `pad_escape` / `max_uncoupled` for expected pad fanout regions).
3. Re-run `kinema rules` and `kinema check --strict`.

See also:
- [Physical Design Rules: Length, Skew, and Differential Pairs](../guides/constraints.md)
- [Rule: diffpair-invalid](diffpair-invalid.md)
