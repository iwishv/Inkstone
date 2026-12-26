# Inkstone Linux text rendering

Based on cosmic-text 0.14.2 from crates.io, under MIT OR Apache-2.0.
The local Cargo manifest omits upstream test and benchmark targets and their
development dependencies. Cargo selects this copy via the root patch table.

Inkstone changes in src/shape.rs and src/font/system.rs

- Each font system reuses up to 32 Rustybuzz OpenType plans. Keys cover the
  face, direction, script, language, and features passed to the planner.
- For left-to-right runs of BMP Unified Ideographs, Extension A and common
  Chinese punctuation, skip fallback faces with no cmap entry for any
  character in the run. Keep full shaping for partial coverage, variation
  selectors, combining marks and other scripts.
- Cache single-glyph results by code point, direction and full attributes.
  Set byte offsets again at the destination. Clear at 8192 entries and
  invalidate both caches before mutable access to the font database.

When upgrading, compare ShapeLine and wrapped LayoutLine results against
unmodified upstream, including mixed scripts, fallback fonts, repeated Han
characters at different offsets, combining marks and variation selectors.
