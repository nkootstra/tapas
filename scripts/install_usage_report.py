"""Install a self-contained Tapas usage report using only the Python standard library."""

import argparse
from pathlib import Path
import tempfile
import zipfile


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("destination", type=Path, help="Output .pyz file to create or replace")
    destination = parser.parse_args().destination
    scripts = Path(__file__).resolve().parent
    destination.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=destination.parent) as directory:
        app = Path(directory) / "tapas-discover.pyz"
        with zipfile.ZipFile(app, "w", compression=zipfile.ZIP_DEFLATED) as archive:
            for name in ("usage_report.py", "catalog_source.py"):
                archive.write(scripts / name, name)
            archive.write(scripts.parent / "src/catalog.rs", "catalog.rs")
            archive.write(scripts.parent / "LICENSE", "LICENSE")
            archive.writestr("__main__.py", """\
import pkgutil
import usage_report

catalog = pkgutil.get_data("usage_report", "catalog.rs").decode("utf-8")
raise SystemExit(usage_report.main(bundled_catalog=catalog))
""")
        app.replace(destination)


if __name__ == "__main__":
    main()
