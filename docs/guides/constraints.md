---
id: constraints
title: Physical Design Rules: Length, Skew, and Differential Pairs
aliases: [rules, length, skew, diffpair, usb, length-matching, maximum-trace-length, dru]
summary: Declare and verify maximum trace length, matched-group skew, and differential pair polarity and width/gap constraints in kinema.toml and KiCad .kicad_dru.
category: guide
---

# Physical Design Rules: Length, Skew, and Differential Pairs

`kinema rules` generates KiCad `.kicad_pro` netclasses and `.kicad_dru` custom rules from Verilog attributes and `kinema.toml`. `kinema check` (and `kinema check --strict`) validates rule selectors and verifies routed copper geometry directly on `board.kicad_pcb` alongside KiCad DRC.

## 1. Maximum Trace Length (`[rules.length.<name>]`)

Use `[rules.length.<name>]` in `kinema.toml` to bound routed trace length with explicit units (`mm` or `mil`). You can select nets by `netclass` and/or explicit hierarchical `nets`, and exclude specific branched nets with `exclude`.

### Example: QSPI Bus Length Limit Excluding a Branched Net

Suppose `MCU.QSPI_SCLK`, `MCU.QSPI_SD0`–`SD3`, and `MCU.QSPI_SS` share the `QSPI` netclass, while `MCU.QSPI_SS` also branches to a `BOOTSEL` button so its total net length does not represent the flash path:

```toml
[netclass.QSPI]
track_width = "0.15mm"
clearance = "0.15mm"

[rules.length.qspi_length]
netclass = "QSPI"
exclude = ["MCU.QSPI_SS"]
max = "17mm"
```

Running `kinema rules` reproducibly generates the equivalent KiCad `.kicad_dru` constraint:

```lisp
(rule "qspi_length"
  (condition "A.NetClass == 'QSPI' && A.NetName != 'MCU.QSPI_SS'")
  (constraint length (max 17mm))
)
```

### How Branches and Vias Contribute to Length

Both KiCad DRC and Kinema's board-level check measure total routed length for a net as:
- **Copper length**: Sum of all routed `(segment ...)` Euclidean lengths and `(arc ...)` circular arc lengths belonging to the net, **including all branches and stubs**. Exclude branched nets (such as `MCU.QSPI_SS` reaching `BOOTSEL`) via `exclude = [...]` when total copper length over-counts the critical path.
- **Via barrel length**: Each `(via ...)` on the net adds the board thickness from `(general (thickness ...))` in `board.kicad_pcb` (default `1.6mm`).

Selectors are validated strictly against the elaborated IR: missing units, non-positive values, unknown net names, or selectors matching zero nets are reported as [`rule-config-invalid`](../rules/rule-config-invalid.md).

## 2. Length Matching & Skew Constraints (`[rules.skew.<name>]`)

Use `[rules.skew.<name>]` to limit the maximum routed length difference (`longest - shortest`) across a matched group of at least two distinct hierarchical nets—without changing their netclass assignment.

### Example: Matched QSPI Data Lines

Keep `MCU.QSPI_SD0` through `MCU.QSPI_SD3` within `1mm` of each other while leaving `MCU.QSPI_SCLK` (deliberately short) and `MCU.QSPI_SS` (branched) outside the matched group:

```toml
[rules.skew.qspi_data_skew]
nets = ["MCU.QSPI_SD0", "MCU.QSPI_SD1", "MCU.QSPI_SD2", "MCU.QSPI_SD3"]
max = "1mm"
```

Running `kinema rules` deterministically emits:

```lisp
(rule "qspi_data_skew"
  (condition "A.NetName == 'MCU.QSPI_SD0' || A.NetName == 'MCU.QSPI_SD1' || A.NetName == 'MCU.QSPI_SD2' || A.NetName == 'MCU.QSPI_SD3'")
  (constraint skew (max 1mm))
)
```

Run `kinema check --strict` to verify both [`length-exceeded`](../rules/length-exceeded.md) and [`skew-exceeded`](../rules/skew-exceeded.md) (as well as KiCad DRC violations).

## 3. Differential Pairs & USB Constraints (`diffpair` and `[rules.diffpair.<name>]`)

Kinema separates differential pair capabilities into three explicit layers:

| Layer | Where Declared | What It Checks / Does |
| :--- | :--- | :--- |
| **1. Logical membership & polarity** | `(* diffpair = "USB_D" *)` on `_P`/`_N` wires in `.v` | `kinema check --stage lint` validates 2-wire `_P`/`_N` membership (`diffpair-invalid`) and catches reversed polarity at complementary IC/connector ports (`DP`/`DN`, `DP`/`DM`, `USB_DP`/`USB_DM`, `DP1`/`DN1`, `D_P`/`D_N`, `D_P`/`D_M`) or across 2-pin series components — including across hierarchical module boundaries (`diffpair-mismatch`). `kinema check --stage equiv` catches swapped P/N pads on the PCB (`diffpair-mismatch` + `net-partition-mismatch`). |
| **2. Default routing dimensions** | `[netclass.USB]` (`diff_pair_width`, `diff_pair_gap`) in `kinema.toml` | Exported to `.kicad_pro` as KiCad's default interactive routing dimensions. **Not** enforced as hard DRC pass/fail limits by themselves. |
| **3. Opt-in enforceable geometry limits** | `[rules.diffpair.<name>]` in `kinema.toml` | Selects pairs by unique bare name (e.g. `RP_USB_D`) or full hierarchical name (e.g. `MCU.RP_USB_D`). Verifies routed copper width, same-layer edge-to-edge gap (respecting `pad_escape` and `max_uncoupled`), and intra-pair skew during `kinema check` (`diffpair-mismatch`), and emits non-conflicting bounds to KiCad `.kicad_dru`. |

### Modeling USB D+/D− Across Series Termination Resistors

Series termination resistors split a USB link into two electrical net pairs—one on the connector side and one on the MCU side. Declare each side as its own `diffpair` sharing the `USB` netclass:

```verilog-fragment
(* diffpair = "USB_CON", netclass = "USB" *)
wire USB_CON_P;
(* diffpair = "USB_CON", netclass = "USB" *)
wire USB_CON_N;

(* diffpair = "USB_MCU", netclass = "USB" *)
wire USB_MCU_P;
(* diffpair = "USB_MCU", netclass = "USB" *)
wire USB_MCU_N;

USB_CONN J1 (.DP(USB_CON_P), .DN(USB_CON_N));
R #(.value("27")) R1 (.A(USB_CON_P), .B(USB_MCU_P));
R #(.value("27")) R2 (.A(USB_CON_N), .B(USB_MCU_N));
MCU_IC U1 (.USB_DP(USB_MCU_P), .USB_DN(USB_MCU_N));
```

Configure routing defaults in `[netclass.USB]` and opt-in enforceable limits in `[rules.diffpair.*]`:

```toml
[netclass.USB]
diff_pair_width = "0.25mm"
diff_pair_gap = "0.15mm"

[rules.diffpair.usb_con]
pair = "USB_CON"
min_width = "0.22mm"
max_width = "0.28mm"
min_gap = "0.12mm"
max_gap = "0.18mm"
max_skew = "0.5mm"
pad_escape = "2mm"
max_uncoupled = "1mm"

[rules.diffpair.usb_mcu]
pair = "USB_MCU"
min_width = "0.22mm"
max_width = "0.28mm"
min_gap = "0.12mm"
max_gap = "0.18mm"
pad_escape = "2mm"
```

### Pad Escapes, Uncoupled Sections, and `.kicad_dru` vs. Kinema `equiv` Enforcement

- `pad_escape` (default `0mm`): Radius around each connected pad center where segments are treated as pad-escape fanout and excluded from coupled width/gap enforcement (useful when escaping fine-pitch USB-C, QFN, or 0603 series-resistor pads).
- `max_uncoupled` (default `0mm`): Total routed length outside pad-escape zones permitted to exceed `max_gap` (e.g., short transitions around vias or series pads) before raising [`diffpair-mismatch`](../rules/diffpair-mismatch.md).

Because KiCad DRC evaluates `.kicad_dru` `track_width` and `diff_pair_gap (max ...)` uniformly without `pad_escape` or `max_uncoupled` exemptions, `kinema rules` avoids emitting `.kicad_dru` clauses that would contradict configured escape/uncoupled tolerances:

| `[rules.diffpair.*]` bound | Enforced by Kinema `equiv` | Emitted to KiCad `.kicad_dru` |
| :--- | :--- | :--- |
| `min_width` / `max_width` | Always (segments/arcs outside `pad_escape`) | Only when `pad_escape == 0` |
| `min_gap` | Always (segments outside `pad_escape`) | Always (`diff_pair_gap (min ...)`) |
| `max_gap` | Always (outside `pad_escape`, allowing up to `max_uncoupled`) | Only when `pad_escape == 0` **and** `max_uncoupled == 0` |
| `max_skew` | Always (copper + via barrel length) | Always (`skew (max ...)`) |

If no `.kicad_dru` clauses remain for a rule (for example, a rule with only `max_gap` and `pad_escape = "2mm"`), no empty `(rule ...)` block is written to `.kicad_dru`; Kinema still verifies all bounds during `kinema check` / `kinema check --strict`.

## Running Verification

```bash
kinema rules
kinema check --strict
```

See also:
- [Connection Model, Nearby Pattern, and Decoupling](connection.md)
- [End-to-End PCB Design & Verification Workflow](workflow.md)
- [Rule: length-exceeded](../rules/length-exceeded.md)
- [Rule: skew-exceeded](../rules/skew-exceeded.md)
- [Rule: diffpair-mismatch](../rules/diffpair-mismatch.md)
- [Rule: rule-config-invalid](../rules/rule-config-invalid.md)
