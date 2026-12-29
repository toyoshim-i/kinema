---
id: length-exceeded
title: "Rule: length-exceeded"
aliases: [trace-length, max-length]
summary: Routed copper trace length (including branches and via barrel contributions) violates a [rules.length.*] constraint.
category: rule
---

# Rule: `length-exceeded`

## Problem / Symptom
Board verification detected a net whose total routed trace length violates the `max` or `min` bound declared in `[rules.length.<name>]` in `kinema.toml`.

## Root Cause
The total routed length of the net—measured as the sum of all routed `(segment ...)` and `(arc ...)` copper lengths (including branches) plus `via_count * board_thickness`—is outside the configured bound.

## Remediation
1. Shorten the routed path or reduce layer transitions (vias) on the flagged net so total routed length stays within the configured limit.
2. If the net intentionally branches to an auxiliary feature (such as a `BOOTSEL` button on `MCU.QSPI_SS`) whose extra copper length does not reflect the critical signal path, add that hierarchical net name to `exclude = [...]` in `[rules.length.<name>]`.
3. Re-run `kinema rules` and `kinema check --strict`.

See also:
- [Physical Design Rules: Length, Skew, and Differential Pairs](../guides/constraints.md)
- [Rule: skew-exceeded](skew-exceeded.md)
