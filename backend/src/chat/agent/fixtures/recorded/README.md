# Recorded agent answers

Real answers from the raw-mode gate test run on 2026-12-06 (ComfyUI v0.46.0, Qwen3.5 9B int8 `qwen3.5_9b_int8_convrot`, RTX 4080 SUPER 16 GB). Each file is `TextGenerateV2` output 0 only (the answer, with the reasoning already taken out by ComfyUI), copied word for word: UTF-8, no trailing newline. `_off` and `_on` say whether thinking was on.

The gate's `edit_image` tool named its text parameter `prompt`. The final schema calls it `instruction` (#405), so these files still say `prompt`. The parser never checks argument names, so they parse either way.

| File                        | What it holds                                                |
| --------------------------- | ------------------------------------------------------------ |
| `t3_call_off.txt`           | An `edit_image` call on img_1                                |
| `t3_after_off.txt`          | The reply after the tool result                              |
| `t3_call_on.txt`            | An `edit_image` call on img_1                                |
| `t3_after_on.txt`           | The reply after the tool result                              |
| `gate_3turn_2img.txt`       | The 3-turn, 2-picture gate conversation's call, on img_2     |
| `x2_text_plus_call_off.txt` | A short line, then an `edit_image` call                      |
| `x3_text_plus_call_on.txt`  | A short line, then an `edit_image` call                      |
| `x4_chitchat.txt`           | Small talk, no call                                          |
| `x5_generate_count.txt`     | A `generate_image` call with `count` (it arrives as text: 2) |
| `l1_long_prompt.txt`        | An `edit_image` call, long-prompt case                       |
| `l2_long_prompt.txt`        | An `edit_image` call, long-prompt case                       |
| `t2_multiturn_on.txt`       | A multi-turn recall reply; keeps its curly apostrophe (’)    |
