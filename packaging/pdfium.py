"""Stage native PDFium and its redistribution notices from the pinned wheel."""
from importlib.metadata import distribution
from pathlib import Path
from shutil import copy2
import sys

runtime = Path("target/runtime")
windows = sys.platform == "win32"
lib = "pdfium.dll" if windows else "libpdfium.so"
wheel = distribution("pypdfium2")
copy2(wheel.locate_file("pypdfium2_raw/" + lib), runtime / lib)
for item in wheel.files:
    if "license" in str(item).lower() or "notice" in item.name.lower():
        dest = runtime / "licenses" / item
        dest.parent.mkdir(parents=True, exist_ok=True)
        copy2(wheel.locate_file(item), dest)
if not (runtime / "licenses").exists():
    raise RuntimeError("PDFium notices missing")
if windows:
    from PIL import Image
    Image.open("assets/icons/Inkstone.png").save("target/Inkstone.ico")
