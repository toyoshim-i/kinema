---
id: skew-exceeded
title: "Rule: skew-exceeded"
aliases: [length-matching, matched-group-skew]
summary: Routed length difference between the longest and shortest nets in a matched group exceeds a [rules.skew.*] limit.
category: rule
---

# Rule: `skew-exceeded`

## Problem / Symptom
Board verification detected that the difference between the longest and shortest routed nets in a `[rules.skew.<name>]` matched group exceeds its `max` tolerance.

## Root Cause
One or more nets in the matched group (for example `MCU.QSPI_SD0`–`MCU.QSPI_SD3`) are significantly longer or shorter than the rest, including via barrel length (`via_count * board_thickness`).

## Remediation
1. Inspect the reported longest and shortest nets and per-net lengths in `kinema check --json`.
2. Add length-tuning meanders to the shorter member(s) or shorten the longest member(s) until `max_len - min_len <= skew.max`.
3. Keep non-matched nets (such as clock or chip-select lines) out of the `[rules.skew.<name>]` `nets` list.
4. Re-run `kinema check --strict`.

See also:
- [Physical Design Rules: Length, Skew, and Differential Pairs](../guides/constraints.md)
- [Rule: length-exceeded](length-exceeded.md)
