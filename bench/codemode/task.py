"""Task prompt shared by all modes."""
import os

HERE = os.path.dirname(os.path.abspath(__file__))

HINTS = {
    "mcp": ("You have the Pivxel drawing tools as MCP tools. Call them directly; tools such as set_pixels, "
            "fill_rect, draw_line, draw_ellipse and flood_fill can paint many pixels per call."),
    "py": ("You have one tool, run_python. Write Python that calls the Pivxel API functions listed in the tool "
           "description (already imported) and print() anything you want to see. One script can do the whole "
           "drawing, including the save and export calls."),
    "ts": ("You have one tool, run_typescript. Write TypeScript that calls the Pivxel API functions listed in the "
           "tool description (already in scope, no imports) and console.log() anything you want to see. One "
           "script can do the whole drawing, including the save and export calls."),
}


def build_prompt(mode, out_dir):
    with open(os.path.join(HERE, "prompt.txt"), encoding="utf-8") as fh:
        tpl = fh.read()
    return tpl.format(out_dir=out_dir, hint=HINTS[mode]).strip() + "\n"
