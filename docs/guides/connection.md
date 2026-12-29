---
id: connection
title: Connection Model, Nearby Pattern, and Decoupling
aliases: [nearby, join, decouple, bypass, placement, decoupling, distance]
summary: How to model sensitive routing topology such as bypass capacitors and verify maximum decoupling placement distance using nearby and join.
category: guide
---

# Connection Model: `nearby`, `join` & Decoupling Distance

In KiCad and physical PCB design, all pads on a power rail (e.g. `VCC` or `GND`) belong to the same logical net. However, in physical layout, high-frequency bypass capacitors must be placed immediately adjacent to specific IC power pins before the rail connects to the rest of the plane.

Kinema models this physical routing proximity using the `(* nearby *)` attribute and structural `join` primitives, and can optionally enforce a measurable physical placement bound via `(* nearby = "<distance>" *)`.

See [Rule: decouple-missing](../rules/decouple-missing.md) when an IC requires decoupling caps, and [Rule: nearby-distance](../rules/nearby-distance.md) when a capacitor is placed too far from its target pin.

## Structural Topology

1. Declare a hub wire with `(* nearby *)` (unbounded) or `(* nearby = "3mm" *)` (enforced physical maximum distance, units `mm` or `mil`).
2. Connect each participating component pin to a dedicated pin-wire named `<instance>_<port>`.
3. Connect each pin-wire to the hub using `join j_<pin-wire> (.P(hub), .C(pin-wire));`.
4. Connect the hub to the main power net using `join j_<hub> (.P(main_net), .C(hub));`.

Unbounded `(* nearby *)` hubs continue to check logical grouping without enforcing a physical distance limit.

## Distance Metric, Rotation, and Opposite-Side Pads

When `(* nearby = "<limit>" *)` is set, `kinema check` (and `kinema check --stage equiv` / `kinema check --strict`) resolves the actual pad coordinates from `board.kicad_pcb`:

- **Metric**: **2D planar (XY) pad-centre Euclidean distance** in millimetres between the supply pad (anchor pad with `decouple = "required"` or `power_in`/`power_out`) and each paired member pad (such as a decoupling capacitor pad).
- **Rotated footprints**: Local pad offsets `(at px py)` are transformed by the footprint anchor `(at fx fy rot)` using KiCad's screen-CCW coordinate convention before computing distance.
- **Opposite-side pads (`F.Cu` vs. `B.Cu`)**: Measured using planar XY pad-centre projection (board thickness is not added), so a bypass capacitor placed directly underneath a supply pin on the opposite copper layer has near-zero planar distance. Diagnostics explicitly record `same_side` and each pad's copper layer (`F.Cu`, `B.Cu`, or `*.Cu`).

## Minimal Example: Two Supply Pins & Two Capacitors on the Same Rail

When an IC has multiple supply pins sharing `V3_3`, give each supply pin its own bounded `nearby` hub so each capacitor is verified against the exact pin it serves:

```verilog-fragment
// Pin 1 supply + bypass cap C1 within 3mm
(* nearby = "3mm" *)
wire v3_3_u1_p1;
wire U1_VDD1;
wire C1_A;

join j_v3_3_u1_p1 (.P(V3_3), .C(v3_3_u1_p1));
join j_U1_VDD1 (.P(v3_3_u1_p1), .C(U1_VDD1));
join j_C1_A (.P(v3_3_u1_p1), .C(C1_A));

// Pin 2 supply + bypass cap C2 within 3mm on the same V3_3 rail
(* nearby = "3mm" *)
wire v3_3_u1_p2;
wire U1_VDD2;
wire C2_A;

join j_v3_3_u1_p2 (.P(V3_3), .C(v3_3_u1_p2));
join j_U1_VDD2 (.P(v3_3_u1_p2), .C(U1_VDD2));
join j_C2_A (.P(v3_3_u1_p2), .C(C2_A));

MCU_IC U1 (
    .VDD1(U1_VDD1),
    .VDD2(U1_VDD2),
    .GND(GND)
);

(* footprint = "Capacitor_SMD:C_0603_1608Metric" *)
C #(.value("100n")) C1 (.A(C1_A), .B(GND));

(* footprint = "Capacitor_SMD:C_0603_1608Metric" *)
C #(.value("100n")) C2 (.A(C2_A), .B(GND));
```

## Verifying Placement Distance

Run equivalence verification (human-readable or JSON):

```bash
kinema check --stage equiv
kinema check --stage equiv --json
```

When a capacitor is placed farther than `3mm` from its supply pad, Kinema reports [`nearby-distance`](../rules/nearby-distance.md) with both component references, pad numbers, measured planar distance, pad coordinates, layer side, and configured limit.

See also:
- [Physical Design Rules: Length, Skew, and Differential Pairs](constraints.md)
- [Component Identity & Refactoring](identity.md)
- [Rule: decouple-missing](../rules/decouple-missing.md)
- [Rule: nearby-distance](../rules/nearby-distance.md)
