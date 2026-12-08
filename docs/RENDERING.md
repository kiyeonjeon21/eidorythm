# Rendering

This document fixes how an evaluated scene becomes pixels.
A frame is made in four steps: the project is evaluated at an exact time (`eidorythm_eval::evaluate`), the image and font files the scene uses are loaded (`load_assets`), the scene is lowered to a backend-independent draw list (`lower`), and a renderer turns the list into an RGBA image.
Every rule below holds for every backend; where a rule belongs to one step, that step is named.

## Coordinates

The origin is the top-left corner of the canvas.
`x` grows to the right and `y` grows downward.
Coordinates, sizes, stroke widths, font sizes and clip rectangles are in pixels of the composition's canvas.
A pixel `(x, y)` covers the square from `(x, y)` to `(x + 1, y + 1)`, so a shape edge on an integer coordinate falls between two pixels.

## Color pipeline

Colors in the project file and in the evaluated scene are sRGB with straight (not premultiplied) alpha, as `f64` channels from 0 to 1.
Lowering converts each channel to 8 bits: the value is clamped to 0 to 1, multiplied by 255 and rounded to the nearest integer, with halves rounded away from zero, so 0.5 becomes 128.
No gamma conversion happens anywhere: sRGB values are used as they are.
Renderers composite on premultiplied values.
Source-over is the only blend mode.
The canvas starts fully transparent, so a pixel where nothing is drawn is `(0, 0, 0, 0)` in the output.
The output image, and every PNG written from it, is 8-bit sRGB RGBA with straight alpha.

## Draw order

Nodes are drawn in the order of the evaluated scene, which is the depth-first order of the project file: a node first, then its children, then its next sibling.
A later node covers an earlier one.
The children of a `group` or an instanced `composition` are drawn where the group stands in that order, so they cover nodes before the group and are covered by nodes after it.

## Visibility

A node is drawn only when it is visible at the evaluated time.
A node with an empty `visibility` list is always visible; otherwise it is visible only inside one of its intervals, measured on its parent's timeline.
A hidden node draws nothing, pushes no clip, and hides all of its descendants.
A node whose accumulated opacity is 0 draws nothing in the same way.

## Opacity

The opacity of a node is the product of its own opacity and the opacities of all its ancestors, clamped to 0 to 1.
Opacity applies to each drawn item on its own: the alpha of a fill, stroke or glyph color is multiplied by the opacity and rounded once to 8 bits, and every pixel of an image has its alpha multiplied by it.
There is no isolated group layer.
So where two children of a half-opaque group overlap, both are visible in the overlap and the overlap is darker than either child alone, instead of the group fading as one flat picture.
Likewise, where the stroke of a half-opaque shape overlaps its own fill (the inner half of the stroke), the stroke blends over the fill.
The `opacity` golden shows both effects.

## Clipping

A clip is a rectangle, or a rounded rectangle when its `corner_radius` is positive, in the node's local coordinates.
The node's world transform (including the output scale, see below) applies to it, so the clip of a rotated node is rotated too.
The clip of a `group` or `composition` node confines that node's descendants: it stays active for every following node that is deeper in the tree, and ends at the first node that is not.
The clip of any other node confines only that node's own fill, stroke, glyphs or image.
Nested clips intersect.
Clip edges are antialiased.

## Shapes and strokes

A `rect`, `rounded_rect` or `ellipse` occupies the box from its local origin to its `size`.
A rounded rectangle's corner radius is clamped to half the shorter side.
A `path` uses the points of its commands in local coordinates.
Shapes are filled with the non-zero fill rule.
A shape is filled first and then stroked on top.
A stroke is centered on the outline, so half of its width lies inside the shape and half outside.
The stroke width is in local units, so a scaled node has a scaled stroke; a width of 0 draws no stroke.

## Transforms

Every node has a world transform from its local coordinates to the canvas.
It is the affine matrix `[a, b, c, d, e, f]` mapping a point `(x, y)` to `(a * x + c * y + e, b * x + d * y + f)`, the order of `kurbo::Affine::new`.
A node's local transform is `translate(position) * rotate(rotation) * scale(scale) * translate(-anchor)`, so the anchor point lands on the position and rotation and scale happen about it.
Rotation is in degrees and clockwise on screen, because `y` grows downward.
A child's world transform is its parent's world transform applied after its own local transform.
A transform whose determinant is 0, or that is not finite, maps nothing onto an area: the node draws nothing, pushes no clip and hides its descendants.

## Text

Text is shaped by Parley into glyph runs with fixed positions, so every backend draws the same glyphs at the same places.
Two static Inter 4.1 files are bundled and embedded in the renderer: Inter Regular (`fixtures/fonts/Inter-Regular.ttf`) and Inter SemiBold (`fixtures/fonts/Inter-SemiBold.ttf`).
Both are under the SIL Open Font License 1.1 of The Inter Project Authors, in `fixtures/fonts/Inter-LICENSE.txt`.
A `text` node with `font: null` uses the bundled file its `font_weight` names: `regular` picks Inter Regular and `semibold` picks Inter SemiBold.
A text node that names a font asset uses that TrueType or OpenType file instead, and the bundled weights do not apply to it.
The file itself decides the face, so its `font_weight` must be `regular`.
Each text node is shaped with exactly one font file, so no family or weight matching takes place.
System fonts are never discovered or used.
The text is laid out as a single line without wrapping, and the top-left corner of the line box is at the node's local origin.
The font size is in local units.
The letter spacing is in local units too, the same unit as the font size.
Parley adds it to the advance after every character, the last one included, so the line's layout box grows by the spacing once per character.
A positive spacing widens the line and a negative one tightens it; the first glyph stays at the origin either way.
A spacing of 0 leaves the layout exactly as it is without letter spacing.
Glyphs are drawn without hinting.
Empty text, a font size of 0 or less, and text that shapes to no glyphs draw nothing.

## Images

Image assets must be PNG files.
Any PNG color type and bit depth is accepted and converted to 8-bit straight-alpha RGBA.
The image is stretched over the box from the node's local origin to its `size`, non-uniformly if the aspect ratios differ.
It is sampled bilinearly and clamped at its edges.
An asset path is resolved relative to the directory of the project file.
An asset file larger than 64 MiB (`MAX_ASSET_BYTES`) is refused, and so is an image larger than the renderer limits below.
Only the assets the evaluated scene refers to are loaded.

## Output size and the resolution override

A frame is rendered at the composition's canvas size unless another output size is requested.
Each side must be from 1 to 8192 pixels (`MAX_DIMENSION`), with at most 4096 x 4096 pixels in total (`MAX_PIXELS`).
With a different output size, the whole scene is scaled from the canvas to the output size after every node's own transform: a 1920 x 1080 composition rendered at 960 x 540 draws everything at half size.
If the output aspect ratio differs from the canvas, the scale is non-uniform and the picture is stretched.

## Backends

The CPU backend (`CpuRenderer`, on `vello_cpu`) renders every draw command and is the correctness oracle.
It is the only backend the `frame` command uses, and the backend name it reports is the one that actually rendered.
The GPU backend (`GpuRenderer`, Vello on wgpu, behind the `gpu` cargo feature) accepts the same draw commands, but only the fixed probe scene is compared against the CPU backend, within the separate CPU-versus-GPU tolerance recorded in `docs/adr/0001-rendering-stack.md`.
No backend opens a window.

## Determinism

Rendering the same evaluated scene at the same size with the CPU backend on the same machine gives identical pixels, and the same PNG bytes.
Lowering is pure: it reads no file, clock or random source.
Identical output across different machines is not claimed; a different CPU may round antialiased edges or bilinear samples slightly differently, which is what the golden tolerance allows for.

## Golden images

Golden tests render one small project per primitive and compare the result with a committed PNG.
Each case is a canonical `.eido` project in `fixtures/golden/` with its golden `<case>.png` beside it: `shapes`, `stroke`, `clip`, `opacity`, `layer_order`, `transform`, `text`, `text_style` and `image`.
The `image` case reads its PNG asset from `fixtures/golden/assets/`.
The `text_style` case draws a regular line at letter spacing 0, a semibold line with negative spacing and an uppercase regular line with positive spacing.
Each test loads and validates the project, evaluates its composition `main` at 1/2 s, loads its assets, lowers it at the canvas size and renders it on the CPU backend.
A render passes when it stays within both golden tolerances, defined in `crates/eidorythm-render/src/tolerance.rs`:

- `GOLDEN_MAX_CHANNEL_DIFF_TOLERANCE = 8`: no channel of any pixel may differ by more than 8 levels of 255.
- `GOLDEN_MEAN_CHANNEL_DIFF_TOLERANCE = 0.02`: the mean absolute difference over every channel of every pixel may be at most 0.02.

A re-render on the machine that produced the goldens is identical, a difference of 0.
The maximum leaves room for a few levels of rounding on edge pixels on another machine, while a moved edge, a missing item or a wrong color differs by far more.
The mean catches small changes spread over the whole image, such as a background off by 3 levels, which stay under the maximum.
These limits are much tighter than the CPU-versus-GPU ones (72 and 0.15), which cover two different rasterizers.

Run the golden tests with:

```sh
cargo test -p eidorythm-render --test golden
```

A missing golden fails the test with a message that names the regeneration command.
When a render differs beyond the tolerance, the test writes the render as `golden-<case>-actual.png` under Cargo's target temporary directory for inspection, never into the repository.

Normal test runs only read the goldens.
To regenerate them after an intended change, run:

```sh
EIDORYTHM_UPDATE_GOLDENS=1 cargo test -p eidorythm-render --no-default-features --test golden
```

Only with `EIDORYTHM_UPDATE_GOLDENS=1` do the tests write the PNGs, over the goldens, instead of comparing.
View every regenerated PNG to confirm it shows what its case claims before committing it.
