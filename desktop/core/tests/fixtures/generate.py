"""Regenerate the checked-in desktop reader fixtures using Pillow and the RAR CLI."""

import io
import os
import shutil
import subprocess
import sys
from pathlib import Path
from tempfile import TemporaryDirectory
from zipfile import ZIP_DEFLATED, ZipFile, ZipInfo

from PIL import Image, ImageDraw

DEST = Path(__file__).resolve().parent
DESKTOP = DEST.parents[2]
sys.dont_write_bytecode = True
sys.path[:0] = [
    str(DESKTOP.parent / "tools/sample-library"),
    str(DESKTOP / "spike/pdf"),
]
from fixtures import main as make_pdf_fixtures
from make_fixtures import (
    COMICINFO,
    CONTAINER,
    _write_epub,
    epub2_ncx_only,
    epub3,
    fixed_layout,
)


def scripted_epub(dest):
    package = """<package xmlns="http://www.idpf.org/2007/opf" version="3.0" unique-identifier="book-id">
  <metadata xmlns:dc="http://purl.org/dc/elements/1.1/">
    <dc:identifier id="book-id">urn:uuid:57fa8a56-f03a-4aa4-b1ef-dcf3c4eb7d77</dc:identifier>
    <dc:title>Scripted Fixture</dc:title><dc:language>en</dc:language>
    <meta property="dcterms:modified">2026-01-01T00:00:00Z</meta>
  </metadata>
  <manifest>
    <item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/>
    <item id="chapter" href="chapter.xhtml" media-type="application/xhtml+xml" properties="scripted remote-resources"/>
    <item id="script" href="label.js" media-type="text/javascript"/>
    <item id="image" href="https://reader-fixture.invalid/pixel.png" media-type="image/png"/>
    <item id="local-image" href="local.png" media-type="image/png"/>
    <item id="local-style" href="chapter.css" media-type="text/css"/>
  </manifest>
  <spine><itemref idref="chapter"/></spine>
</package>"""
    nav = """<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops">
<head><title>Contents</title></head><body><nav epub:type="toc">
<ol><li><a href="chapter.xhtml">Fixture chapter</a></li></ol></nav></body></html>"""
    chapter = """<html xmlns="http://www.w3.org/1999/xhtml">
<head><title>Fixture chapter</title><link rel="stylesheet" href="chapter.css"/></head><body>
<p id="label">Fixture text</p>
<img id="local" src="local.png" alt="Local fixture image"/>
<img id="remote" src="https://reader-fixture.invalid/pixel.png" alt="Remote fixture image"/>
<a id="external-link" href="https://reader-fixture.invalid/">External fixture link</a>
<a id="internal-link" href="#label">Jump to the label</a>
<script src="label.js"></script></body></html>"""
    _write_epub(
        dest / "scripted.epub",
        [
            ("META-INF/container.xml", CONTAINER),
            ("OEBPS/content.opf", package),
            ("OEBPS/nav.xhtml", nav),
            ("OEBPS/chapter.xhtml", chapter),
            ("OEBPS/local.png", page(1, (48, 64))),
            ("OEBPS/chapter.css", "#label { border-left: 3px solid rgb(34, 68, 102); }\n"),
            (
                "OEBPS/label.js",
                "document.getElementById('label').textContent = 'Fixture script ran';\n",
            ),
        ],
    )


def page(number, size):
    image = Image.new("RGB", size, "#f5eee1")
    ImageDraw.Draw(image).text((5, 5), str(number), fill="#2b1d14")
    with io.BytesIO() as out:
        image.save(out, format="PNG")
        return out.getvalue()


def comics(dest, scratch):
    entries = {
        "Issue/pages/10.png": page(10, (96, 64)),
        "Issue/pages/2.png": page(2, (48, 64)),
        "Issue/notes.txt": b"This is not a comic page.\n",
        "ComicInfo.xml": COMICINFO.format(
            title="A Generated Issue",
            series="Fixture Series",
            number=2,
            manga="YesAndRightToLeft",
            pages=2,
        ).encode(),
    }
    with ZipFile(dest / "nested.cbz", "w") as archive:
        for name, data in entries.items():
            archive.writestr(ZipInfo(name), data, compress_type=ZIP_DEFLATED)
        archive.writestr(ZipInfo("__MACOSX/Issue/._2.png"), b"metadata")

    for name, data in entries.items():
        path = scratch / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
        os.utime(path, (1_704_067_200, 1_704_067_200))
    for name, mode in [("ordinary.cbr", "-s-"), ("solid.cbr", "-s")]:
        archive = scratch / name
        subprocess.run(
            [
                "rar",
                "a",
                "-idq",
                "-ma5",
                "-m5",
                "-mt1",
                "-ds",
                mode,
                str(archive),
                *entries,
            ],
            cwd=scratch,
            check=True,
        )
        shutil.copyfile(archive, dest / name)

    # Small valid inputs for tests that inject a limit of 8 entries or 4096 pixels.
    with ZipFile(dest / "low-limit.cbz", "w") as archive:
        for number in range(1, 10):
            archive.writestr(ZipInfo(f"{number}.png"), page(number, (65, 65)))


def main():
    epub2_ncx_only(DEST)
    epub3(DEST, "epub3.epub", title="An EPUB 3 Fixture", author="Ada Fixture")
    fixed_layout(DEST, "fixed-layout.epub", title="A Fixed Layout Fixture", pages=3)
    scripted_epub(DEST)
    with TemporaryDirectory() as directory:
        scratch = Path(directory)
        comics(DEST, scratch)
        make_pdf_fixtures(scratch, reader_smoke=True)
        for filename in ("field-guide.pdf", "rotated-scan.pdf"):
            shutil.copyfile(scratch / filename, DEST / filename)


if __name__ == "__main__":
    main()
