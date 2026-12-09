# FLUX 3 Image Klein edit pairs

Ten real Edits for "keep untouched areas" (#397). Each `NN_edit.png` is the raw result of Image mode's Edit with the `flux3-image-klein` Blueprint, before any keep-untouched pass.

How they were made:

- **Originals:** the `z-image-turbo` Blueprint at Image mode's defaults: 1024 × 1024, 8 steps, CFG 1, `res_multistep` / `simple`, int8 model files.
- **Edits:** the `flux3-image-klein` Blueprint at Image mode's defaults: 16 steps, CFG 1, `euler` / `simple`, int8 model files. The edit is sampled at the original's shape scaled to about 1 megapixel, so each edit is 1024 × 1024 too.
- Both graphs come from the app's own recipe compiler, and the original goes into the Edit as the app sends it: the file as-is.
- All PNGs were saved again with only their pixels, so no prompt or workflow is embedded.

| NN  | Original prompt (z-image-turbo)                                                                               | Original seed | Edit instruction (flux3-image-klein)                | Edit seed |
| --- | ------------------------------------------------------------------------------------------------------------- | ------------- | --------------------------------------------------- | --------- |
| 01  | A woman in a denim jacket sitting at a café table by a window, soft daylight, coffee cup in front of her      | 3970001       | Make her jacket red leather                         | 3971001   |
| 02  | A red ceramic mug on a wooden desk next to a laptop and a small potted plant, top-down product photo          | 3970002       | Change the mug to blue                              | 3971002   |
| 03  | A cosy living room with a grey sofa, a yellow armchair, a bookshelf and a rug, evening lamp light             | 3970003       | Replace the yellow armchair with a green velvet one | 3971003   |
| 04  | A narrow European street with cobblestones, a bakery shopfront with a sign that says "BAKERY", people walking | 3970004       | Change the sign to say "COFFEE"                     | 3971004   |
| 05  | A mountain lake at sunrise with a wooden jetty and a small rowing boat                                        | 3970005       | Make it a stormy evening with heavy rain            | 3971005   |
| 06  | A plate of pancakes with blueberries and maple syrup on a white marble table                                  | 3970006       | Add a scoop of vanilla ice cream on top             | 3971006   |
| 07  | A golden retriever sitting on green grass in a park, looking at the camera                                    | 3970007       | Give the dog a red bandana                          | 3971007   |
| 08  | A vintage blue car parked in front of a white garage door                                                     | 3970008       | Open the garage door                                | 3971008   |
| 09  | A watercolour illustration of a lighthouse on a cliff with seagulls                                           | 3970009       | Add a small sailing boat on the sea                 | 3971009   |
| 10  | A cartoon robot mascot standing, full body, on a plain flat pure white background                             | 3970114       | Give the robot a yellow hard hat                    | 3971010   |

Notes:

- **05** is the whole-picture restyle.
- **08:** the model ignored the edit, and the door stays shut. The pair is kept as a real "nothing changed" case.
- **09:** the added boat is very small (far right, on the horizon).
- **10:** the original was made transparent by a script after it was generated. A flood fill from the edges turned the white background and the soft floor shadow see-through, with a 1–2 px soft edge, and left the colour under the transparent pixels as it was. ComfyUI's image loader drops the alpha, so the Edit saw the robot on white and gave back an opaque picture with a white background and the floor shadow. Seed 3970114 was picked over 3970010 because that robot's white head merged with the white background.
- None of these edits moved or zoomed the picture: each lines up with its original within a pixel or two.

What the pass does with each pair at the default settings (locked in by each `NN_expect.json`, #406):

| NN  | Outcome                              | Changed share |
| --- | ------------------------------------ | ------------- |
| 01  | applied                              | about 41%     |
| 02  | applied                              | about 16%     |
| 03  | applied                              | about 7.5%    |
| 04  | applied                              | about 1.6%    |
| 05  | skipped: most of the picture changed | about 64%     |
| 06  | applied                              | about 17%     |
| 07  | applied                              | about 4.3%    |
| 08  | skipped: couldn't find what changed  | none          |
| 09  | applied                              | about 0.16%   |
| 10  | skipped: transparent background      | —             |

- **10 put on white** (its original's colour without the alpha) is checked too, by `robot_on_white_lines_up_without_a_move`: it is applied at about 9.5% (the hat and the head outline the model redrew), with no shift or zoom.
