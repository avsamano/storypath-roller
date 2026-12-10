"""Turn docs/ into GitHub Wiki pages.

Usage: python build_wiki.py DOCS_DIR WIKI_DIR OWNER/REPO

Writes Home.md, one page per doc, _Sidebar.md, and _Footer.md into WIKI_DIR,
and removes wiki pages that no longer have a doc.
"""
from __future__ import annotations

import re
import sys
from pathlib import Path

# docs file -> wiki page name. Order here is the sidebar order within each group.
PAGES = {
    "README.md": "Home",
    "players.md": "For-Players",
    "storyguide.md": "For-the-Storyguide",
    "character-template.md": "Character-Template",
    "rules.md": "Rules",
    "roster.md": "Roster",
    "permissions.md": "Identity-and-Permissions",
    "hosting.md": "Installing-and-Hosting",
    "roadmap.md": "Roadmap",
}

SIDEBAR_GROUPS = [
    ("Using the Bot", ["players.md", "storyguide.md", "character-template.md"]),
    ("Reference", ["rules.md", "roster.md", "permissions.md"]),
    ("Running the Bot", ["hosting.md", "roadmap.md"]),
]

LINK = re.compile(r"\]\(([^)\s]+)\)")


def title(page: str) -> str:
    return page.replace("-", " ")


def rewrite_links(text: str, repo: str) -> str:
    def fix(match: re.Match) -> str:
        target = match.group(1)
        if target.startswith(("http://", "https://", "#", "mailto:")):
            return match.group(0)
        path, _, anchor = target.partition("#")
        anchor = f"#{anchor}" if anchor else ""
        name = Path(path).name
        if path.startswith("images/"):  # pictures live in docs/images in the repository
            return f"](https://raw.githubusercontent.com/{repo}/main/docs/{path})"
        if name in PAGES and not path.startswith(".."):
            return f"]({PAGES[name]}{anchor})"
        clean = path
        while clean.startswith(("../", "./")):
            clean = clean[3:] if clean.startswith("../") else clean[2:]
        return f"](https://github.com/{repo}/blob/main/{clean}{anchor})"

    return LINK.sub(fix, text)


def build(docs: Path, wiki: Path, repo: str) -> None:
    wiki.mkdir(parents=True, exist_ok=True)
    written = set()
    for doc, page in PAGES.items():
        source = docs / doc
        if not source.exists():
            continue
        text = rewrite_links(source.read_text(encoding="utf-8"), repo)
        if page == "Home":
            text = text.replace("# Storypath Roller Docs", "# Storypath Roller", 1)
            text += (f"\nThe code, setup files, and character template are in the "
                     f"[repository](https://github.com/{repo}).\n")
        out = wiki / f"{page}.md"
        out.write_text(text, encoding="utf-8")
        written.add(out.name)

    lines = ["**[Home](Home)**", ""]
    for group, docs_in_group in SIDEBAR_GROUPS:
        lines.append(f"**{group}**")
        lines.append("")
        for doc in docs_in_group:
            lines.append(f"- [{title(PAGES[doc])}]({PAGES[doc]})")
        lines.append("")
    lines.append(f"**[Code on GitHub](https://github.com/{repo})**")
    (wiki / "_Sidebar.md").write_text("\n".join(lines) + "\n", encoding="utf-8")
    (wiki / "_Footer.md").write_text(
        f"These pages are built from the [`docs/` folder](https://github.com/{repo}/tree/main/docs). "
        "Edit them there. Changes made here in the wiki get replaced on the next update.\n",
        encoding="utf-8",
    )
    written |= {"_Sidebar.md", "_Footer.md"}

    for old in wiki.glob("*.md"):
        if old.name not in written:
            old.unlink()


if __name__ == "__main__":
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    build(Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3])
