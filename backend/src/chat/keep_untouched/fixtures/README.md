# Keep untouched areas: edit pairs

Real Edit results that the "keep untouched areas" tests check (`fixture_pairs_match_their_expectations` in `../tests.rs`). #397 added the first pairs and #406 tuned the default values against them; what was learned is in the module doc of `../mod.rs`. The test runs the pairs side by side, one per core, because each takes a few seconds in a debug build.

Put each Blueprint's pairs in a folder named after its Blueprint id:

```
fixtures/
  <blueprint-id>/
    01_original.png   the picture sent to Edit
    01_edit.png       what the Edit Blueprint gave back, unchanged (any size)
    01_expect.json    optional: what the pass should do
```

`NN_expect.json` looks like this:

```json
{ "outcome": "applied", "changed": [0.02, 0.08] }
```

- `outcome` is `"applied"` or a skip reason: `"transparent"`, `"shapeChanged"`, `"moved"`, `"mostChanged"` or `"nothingFound"`.
- `changed` is optional: the lowest and highest share of the picture (0 to 1) the pass may mark as changed when it applies.

A pair without an `NN_expect.json` only has to run without failing and, when applied, give a picture at the original's size.
