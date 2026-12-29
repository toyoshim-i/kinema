---
id: rule-config-invalid
title: "Rule: rule-config-invalid"
aliases: [rules-invalid, invalid-rule-selector]
summary: A length, skew, or differential pair rule in kinema.toml has invalid units, missing members, or an unmatched selector.
category: rule
---

# Rule: `rule-config-invalid`

## Problem / Symptom
Validation of `[rules.length.*]`, `[rules.skew.*]`, or `[rules.diffpair.*]` in `kinema.toml` failed because a bound lacked a valid unit, a net or netclass selector matched nothing in the elaborated design, or a skew group resolved to fewer than two distinct nets.

## Root Cause
- A physical limit omitted units (e.g. `max = "17"` instead of `"17mm"` or `"10mil"`) or used a non-positive value.
- A `min` bound exceeded its corresponding `max` bound.
- A `nets` or `exclude` entry referenced a hierarchical net name that does not exist in the elaborated netlist IR (check exact names with `kinema ir --json`).
- A `netclass` selector matched zero nets, or exclusions removed all selected nets.
- A `[rules.skew.*]` group resolved to fewer than 2 distinct nets.
- A `[rules.diffpair.*]` rule referenced a `pair` name not declared with `(* diffpair = "..." *)` in `.v`.

## Remediation
1. Run `kinema ir --json` to confirm exact hierarchical net names, netclasses, and differential pair names.
2. Specify explicit units (`mm` or `mil`) on every dimension in `kinema.toml`.
3. Re-run `kinema rules` and `kinema check`.

See also:
- [Physical Design Rules: Length, Skew, and Differential Pairs](../guides/constraints.md)
