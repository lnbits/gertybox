"""Create an LNbits runtime ZIP with a single extension directory."""

from pathlib import Path
from zipfile import ZIP_DEFLATED, ZipFile

root = Path(__file__).resolve().parents[1]
output = root / "dist/gertybox.zip"
output.parent.mkdir(exist_ok=True)
with ZipFile(output, "w", compression=ZIP_DEFLATED) as archive:
    for pattern in (
        "config.json",
        "LICENSE",
        "README.md",
        "assets/PixelOperator-LICENSE.txt",
        "static/*",
        "ui/index.html",
        "storage/schema.json",
        "storage/migrations/*.json",
        "wasm/gertybox.wit",
        "wasm/module.wasm",
    ):
        for file in sorted(root.glob(pattern)):
            if file.is_file():
                archive.write(file, "gertybox/" + file.relative_to(root).as_posix())
print(output)
