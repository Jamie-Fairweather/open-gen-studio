"""Render conversations with the real Qwen3.5 chat template (ComfyUI v0.46.0
qwen35_tokenizer/tokenizer_config.json), the way transformers does."""
import json, sys
from jinja2.sandbox import ImmutableSandboxedEnvironment
from jinja2.ext import loopcontrols

cfg = json.load(open(sys.argv[1], encoding="utf-8"))
out_dir = sys.argv[2]


def raise_exception(m):
    raise Exception(m)


def tojson(x, ensure_ascii=False, indent=None, separators=None, sort_keys=False):
    return json.dumps(x, ensure_ascii=ensure_ascii, indent=indent, separators=separators, sort_keys=sort_keys)


env = ImmutableSandboxedEnvironment(trim_blocks=True, lstrip_blocks=True, extensions=[loopcontrols])
env.filters["tojson"] = tojson
env.globals["raise_exception"] = raise_exception
tpl = env.from_string(cfg["chat_template"])

EDIT_IMAGE = {"type": "function", "function": {"name": "edit_image", "description": "Change a picture the way the user asks.", "parameters": {"type": "object", "properties": {"image": {"type": "string", "description": "Handle of the picture to change, such as img_1."}, "prompt": {"type": "string", "description": "What to change, in plain words."}}, "required": ["image", "prompt"]}}}
GENERATE = {"type": "function", "function": {"name": "generate_image", "description": "Make new pictures. Write {a|b} as plain text.", "parameters": {"type": "object", "properties": {"prompt": {"type": "string", "description": "What to draw."}, "count": {"type": "integer", "description": "How many, 1 to 4.", "minimum": 1, "maximum": 4}}, "required": ["prompt"]}}}

SYSTEM = ("You are the assistant inside Open Gen Studio, a local image studio. You make and change pictures with tools. Reply in one or two short, plain sentences.\n\n"
          "Pictures:\n- img_1: the first picture the user sent. Tools: edit_image, inpaint.\n- img_2: the second picture the user sent, and the latest picture. Tools: edit_image, inpaint.")


def img():
    return {"type": "image"}


def txt(t):
    return {"type": "text", "text": t}


gate = [
    {"role": "system", "content": SYSTEM},
    {"role": "user", "content": [img(), txt("Here's my first picture (img_1). What's in it?")]},
    {"role": "assistant", "content": "It's a red circle on a white background."},
    {"role": "user", "content": [img(), txt("Make the triangle in img_2 purple.")]},
]


def render(name, messages, thinking, tools=[EDIT_IMAGE]):
    s = tpl.render(messages=messages, tools=tools, add_generation_prompt=True, enable_thinking=thinking)
    with open(f"{out_dir}/{name}.txt", "w", encoding="utf-8", newline="\n") as f:
        f.write(s)


render("gate_3turn_2img", gate, False)
render("gate_3turn_2img_on", gate, True)

call_text = "<tool_call>\n<function=edit_image>\n<parameter=image>\nimg_2\n</parameter>\n<parameter=prompt>\nmake the triangle purple\n</parameter>\n</function>\n</tool_call>"
response = json.dumps({"new_image": "img_3", "ok": True})
round_on = gate + [
    {"role": "assistant", "content": "Making it purple.\n\n" + call_text, "reasoning_content": "The user wants img_2 changed."},
    {"role": "tool", "content": response},
]
render("tool_round_on", round_on, True)
round_off = gate + [
    {"role": "assistant", "content": call_text},
    {"role": "tool", "content": response},
]
render("tool_round_off", round_off, False)
later = round_on + [
    {"role": "assistant", "content": "Done, the triangle is purple now (img_3)."},
    {"role": "user", "content": [txt("Compare it with "), img(), txt(" and "), img()]},
]
render("after_round_on", later, True)
# The template's own call rendering, for a turn with a call but no echo text.
older_call = gate + [
    {"role": "assistant", "content": "Making it purple.", "tool_calls": [{"function": {"name": "edit_image", "arguments": {"image": "img_2", "prompt": "make the triangle purple"}}}]},
    {"role": "tool", "content": response},
    {"role": "user", "content": "Thanks!"},
]
render("older_call", older_call, False)
render("no_tools", [{"role": "system", "content": "Be brief."}, {"role": "user", "content": "Hi"}], False, tools=None)
render("two_tools", [{"role": "system", "content": "Be brief."}, {"role": "user", "content": "Hi"}], False, tools=[EDIT_IMAGE, GENERATE])
print("ok")
