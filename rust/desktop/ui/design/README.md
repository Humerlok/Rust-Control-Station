# UI artwork

Drawn in [VectorCraft](https://getartcraft.com/apps/vectorcraft); one artboard per asset, and the artboard's name is the asset's name.

- `icons.vectorcraft`: 24x24 icons, 1.75 stroke with round caps. Main tone `#d8dee9` becomes `currentColor`, second tone
  `#88c0d0` becomes `var(--icon-accent, currentColor)`. Use only these two colours.
- `art.vectorcraft`: map markers and empty-screen illustrations, which keep their own colours (Nord palette).

To change or add one: edit the file, export every artboard as SVG (File > Export > Export for Screens) to one folder per
file, then from `rust/desktop/ui` run `node design/import-svg.mjs <icons folder> <art folder>`. It rewrites
`src/icons/generated.ts`; use the assets through `src/icons/Icon.tsx`.
