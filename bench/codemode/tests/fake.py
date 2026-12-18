"""Shared test fixtures: a fake Pivxel tools list and a recording transport."""
import os
import sys

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, HERE)

DOC_PROP = {"type": "string", "description": "Name of an agent document."}

FAKE_TOOLS = [
    {"name": "create_canvas", "description": "Initialize a new pixel canvas. Second sentence.",
     "inputSchema": {"type": "object", "required": ["width", "height"], "properties": {
         "width": {"type": "integer", "minimum": 1, "maximum": 512, "description": "Canvas width"},
         "height": {"type": "integer", "description": "Canvas height"},
         "bg_color": {"type": "string", "default": "transparent", "description": "Background"},
         "doc": DOC_PROP}}},
    {"name": "set_pixels", "description": "Set exact pixel colors.",
     "inputSchema": {"type": "object", "required": ["pixels"], "properties": {
         "pixels": {"type": "array", "description": "pixels", "items": {"type": "object",
                    "required": ["x", "y", "hex"], "properties": {
                        "x": {"type": "integer"}, "y": {"type": "integer"}, "hex": {"type": "string"}}}},
         "doc": DOC_PROP}}},
    {"name": "mirror", "description": "Mirror the layer.",
     "inputSchema": {"type": "object", "properties": {
         "axis": {"type": "string", "enum": ["x", "y", "both"], "description": "axis"},
         "class": {"type": "boolean", "description": "python keyword as a name"},
         "doc": DOC_PROP}}},
    {"name": "save_project", "description": "Save project.",
     "inputSchema": {"type": "object", "required": ["path"], "properties": {
         "path": {"type": "string"}, "doc": DOC_PROP}}},
    {"name": "export_png", "description": "Export PNG.",
     "inputSchema": {"type": "object", "required": ["path"], "properties": {
         "path": {"type": "string"}, "scale": {"type": "integer"}, "doc": DOC_PROP}}},
    {"name": "undo", "description": "Undo.", "inputSchema": {"type": "object", "properties": {"doc": DOC_PROP}}},
]


class Recorder:
    """Transport that records calls and returns a canned JSON result."""

    def __init__(self, text='{"ok": true}', is_error=False):
        self.calls = []
        self.text = text
        self.is_error = is_error

    def __call__(self, name, args):
        self.calls.append((name, dict(args)))
        return {"content": [{"type": "text", "text": self.text}], "isError": self.is_error}
