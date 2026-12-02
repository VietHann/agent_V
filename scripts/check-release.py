"""Validate release metadata before a human-approved publication."""
import json
import re
import sys
import tomllib
from pathlib import Path

def semver(value):
    if not re.fullmatch(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)", value):
        raise SystemExit("Invalid numeric release version")
    return tuple(map(int, value.split(".")))

def validate(version):
    semver(version)
    actual = tomllib.loads(Path("Cargo.toml").read_text())["package"]["version"]
    if version != actual:
        raise SystemExit("Requested version does not match Cargo.toml")
    changelog = Path("CHANGELOG.md").read_text()
    if not re.search(r"^## \[" + re.escape(version) + r"\] - \d{4}-\d{2}-\d{2}$", changelog, re.M):
        raise SystemExit("Missing dated changelog section")
    notes = Path("releases", version + ".md")
    if not notes.is_file():
        raise SystemExit("Missing reviewed release notes")
    content = notes.read_text()
    headings = ["Điểm mới", "Sửa lỗi", "Tương thích và cập nhật", "Kiểm thử", "Giới hạn còn lại"]
    for heading in headings:
        match = re.search(r"^## " + re.escape(heading) + r"\s*\n(.*?)(?=^## |\Z)", content, re.M | re.S)
        if not match or not match.group(1).strip():
            raise SystemExit("Missing release section: " + heading)
    if re.search(r"\b(TODO|TBD|PLACEHOLDER)\b|\[điền", content, re.I):
        raise SystemExit("Unfinished release notes")

if __name__ == "__main__":
    version = sys.argv[1]
    validate(version)
    if len(sys.argv) > 2:
        existing = json.loads(Path(sys.argv[2]).read_text())
        for release in existing:
            tag = release.get("tag_name", "")
            if tag == "v" + version:
                raise SystemExit("Release already exists (including drafts)")
            if not release.get("draft") and not release.get("prerelease") and re.fullmatch(r"v\d+\.\d+\.\d+", tag):
                if semver(tag[1:]) >= semver(version):
                    raise SystemExit("Release version must increase")
    print("Release metadata validated")
