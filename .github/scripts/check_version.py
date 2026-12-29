"""Stop a release whose tag doesn't match the version in pyproject.toml.

Usage: python .github/scripts/check_version.py v1.2.3
"""

import sys
import tomllib
from pathlib import Path

tag = sys.argv[1]
version = tomllib.loads(Path("pyproject.toml").read_text())["project"]["version"]
if tag != f"v{version}":
    sys.exit(f"::error::The release tag is {tag}, but pyproject.toml says {version}. "
             "Nothing was published. Make them match, then create the release again.")
print(f"The tag and pyproject.toml both say {version}.")
