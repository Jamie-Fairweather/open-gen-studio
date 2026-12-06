# Expected render output

Each `.txt` file is the text the agent sends as `TextGenerateV2`'s `prompt` for one test conversation in `../../render.rs`, byte for byte (UTF-8, LF line endings, no extra trailing newline).

They were rendered with Qwen3.5's own chat template, the one bundled with ComfyUI v0.46.0 (`comfy/text_encoders/qwen35_tokenizer/tokenizer_config.json`) and used by the gate test, the way Hugging Face `transformers` renders it (Jinja2, `tojson` as `json.dumps(…, ensure_ascii=False)`). `render_reference.py` rebuilds them:

```sh
python render_reference.py path/to/qwen35_tokenizer/tokenizer_config.json out/
```

| File                  | Conversation                                                                 |
| --------------------- | ---------------------------------------------------------------------------- |
| `gate_3turn_2img.txt` | The gate: edit_image tool, picture 1 and its description, picture 2 to edit  |
| `tool_round_on.txt`   | The gate plus a call with reasoning and its tool result, thinking on         |
| `tool_round_off.txt`  | The gate plus a bare call and its tool result, thinking off                  |
| `after_round_on.txt`  | `tool_round_on` plus a reply and a new user message: older turns, no `think` |
| `older_call.txt`      | A call with no echo text, written in the template's own call format          |
| `two_tools.txt`       | Two tools, one with `{a\|b}` in its description                              |

If the template changes in a future ComfyUI, rebuild these and update `render.rs` to match.
