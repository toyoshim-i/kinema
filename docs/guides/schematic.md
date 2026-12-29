---
id: schematic
title: Schematic Diagram & SVG Generation (kinema graph)
aliases: [svg, graph, diagram, netlistsvg, visualize]
summary: Generate schematic diagram JSON with kinema graph and render SVG schematics with the external netlistsvg tool (hierarchical, per-module, and flat views).
category: guide
---

# Schematic Diagram & SVG Generation (`kinema graph`)

Kinema treats structural Verilog (`.v`) as the single source of truth, and provides built-in schematic diagram export via `kinema graph` so humans and agents can inspect circuits visually as SVG schematics.

## Built-in JSON vs. External SVG Renderer

Schematic rendering is a two-step pipeline:

1. **Built-in (`kinema graph`)**: Offline, zero external dependencies. Elaborates your Verilog project (automatically loading `kinema.toml` libraries and sibling source files) and emits **Yosys-compatible JSON** with analog passive symbols (`r_v`, `c_v`, `l_v`, `d_v`), `ref`/`value` labels, and per-pin `vcc`/`gnd` power symbols.
2. **External renderer (`netlistsvg`)**: An optional third-party Node.js CLI (`npm install -g netlistsvg`) that turns the JSON emitted by `kinema graph` into a visual `.svg` schematic diagram.

## Minimal Render Example

Generate the schematic JSON and render an SVG diagram:

```bash
kinema graph > target/graph.json
netlistsvg target/graph.json -o target/schematic.svg --skin analog.svg
```

If you do not have a custom analog skin file, omit `--skin analog.svg` to use `netlistsvg`'s default skin:

```bash
netlistsvg target/graph.json -o target/schematic.svg
```

## Per-Module Hierarchical Sheets

By default, `kinema graph` preserves module hierarchy so large designs stay readable:

- **Top-level block diagram** (child modules appear as single blocks):
  ```bash
  kinema graph > target/top.json
  netlistsvg target/top.json -o target/top.svg --skin analog.svg
  ```
- **Single sub-module sheet** (by `--module` name or source filename):
  ```bash
  kinema graph --module power_stage > target/power_stage.json
  # or infer the module directly from its source file:
  kinema graph src/power_stage.v > target/power_stage.json
  netlistsvg target/power_stage.json -o target/power_stage.svg --skin analog.svg
  ```
- **All non-leaf modules at once** (writes `<module>.json` for every hierarchical module):
  ```bash
  kinema graph --out-dir target/graph
  for f in target/graph/*.json; do
    netlistsvg "$f" -o "${f%.json}.svg" --skin analog.svg
  done
  ```

## Flat View & Power Net Options

- **Flattened single-sheet schematic** (expands all submodules into leaf components):
  ```bash
  kinema graph --flat > target/flat.json
  netlistsvg target/flat.json -o target/flat.svg --skin analog.svg
  ```
- **Continuous power/ground wires** (disable per-pin `vcc`/`gnd` symbols):
  ```bash
  kinema graph --no-power-symbols > target/graph.json
  ```

See also:
- [End-to-End PCB Design & Verification Workflow](workflow.md)
- [Language Syntax, Grammar & Essential Attributes](syntax.md)
- [Core Design Principles & Operating Guidelines](principles.md)
