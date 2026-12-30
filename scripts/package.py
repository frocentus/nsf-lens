"""Packs the built programs with their licenses as a ZIP file.

python scripts/package.py <target> <name> <output folder>

`target` is the one given to Cargo, `name` goes into the name of the file. It
needs nothing but Python and Cargo.
"""

import json
import pathlib
import re
import subprocess
import sys
import zipfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
LICENSE_FILES = re.compile(r"(licen[sc]e|copying|copyright|notice|unlicense)", re.IGNORECASE)


def licenses(target):
    """The license texts of all libraries that are part of the programs."""
    command = ["cargo", "metadata", "--format-version", "1", "--locked"]
    command += ["--filter-platform", target]
    done = subprocess.run(command, cwd=ROOT, check=True, capture_output=True)
    data = json.loads(done.stdout)
    packages = {p["id"]: p for p in data["packages"]}
    nodes = {n["id"]: n for n in data["resolve"]["nodes"]}
    found, left = set(), list(data["workspace_members"])
    while left:
        package = left.pop()
        if package in found:
            continue
        found.add(package)
        for dependency in nodes[package]["deps"]:
            if any(kind["kind"] is None for kind in dependency["dep_kinds"]):
                left.append(dependency["pkg"])
    out = [
        "The programs contain the Rust standard library (MIT OR Apache-2.0,",
        "https://github.com/rust-lang/rust) and the following libraries.",
    ]
    others = (packages[i] for i in found if i not in data["workspace_members"])
    for package in sorted(others, key=lambda p: p["name"]):
        folder = pathlib.Path(package["manifest_path"]).parent
        files = sorted(f for f in folder.iterdir() if f.is_file() and LICENSE_FILES.search(f.name))
        if not files:
            print(f"{package['name']}: no license file, only '{package['license']}'")
        out.append(f"\n{'=' * 78}\n{package['name']} {package['version']}: {package['license']}")
        out.append(package["repository"] or "")
        for file in files:
            text = file.read_text(encoding="utf-8", errors="replace").strip()
            out.append(f"\n--- {file.name} ---\n\n{text}")
    return "\n".join(out) + "\n"


def main():
    target, name, output = sys.argv[1:]
    version = re.search(r'^version = "(.+)"$', (ROOT / "Cargo.toml").read_text(), re.MULTILINE)[1]
    built = ROOT / "target" / target / "release"
    end = ".exe" if "windows" in target else ""
    programs = [built / f"nsf-lens{end}", built / "examples" / f"write_design{end}"]
    if end:
        # It uses the installed Notes client.
        programs.append(built / "examples" / f"sign_design{end}")
    folder = f"nsf-lens-{version}-{name}"
    file = pathlib.Path(output) / f"{folder}.zip"
    file.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(file, "w", zipfile.ZIP_DEFLATED) as out:
        for program in programs:
            info = zipfile.ZipInfo.from_file(program, f"{folder}/{program.name}")
            info.external_attr = 0o100755 << 16
            info.create_system = 3
            info.compress_type = zipfile.ZIP_DEFLATED
            out.writestr(info, program.read_bytes())
        for document in ["README.md", "NOTICE.md", "LICENSE-APACHE", "LICENSE-UNICODE", "editors/vscode/README.md"]:
            out.write(ROOT / document, f"{folder}/{document}")
        for document in sorted((ROOT / "docs").glob("*.md")):
            out.write(document, f"{folder}/docs/{document.name}")
        for part in sorted((ROOT / "docs/tutorial").iterdir()):
            out.write(part, f"{folder}/docs/tutorial/{part.name}")
        out.writestr(f"{folder}/LICENSES-LIBRARIES.txt", licenses(target))
    print(file, file.stat().st_size)


if __name__ == "__main__":
    main()
